/*
 *************************************************************************************
 * Copyright 2017 Normation SAS
 *************************************************************************************
 *
 * This file is part of Rudder.
 *
 * Rudder is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * In accordance with the terms of section 7 (7. Additional Terms.) of
 * the GNU General Public License version 3, the copyright holders add
 * the following Additional permissions:
 * Notwithstanding to the terms of section 5 (5. Conveying Modified Source
 * Versions) and 6 (6. Conveying Non-Source Forms.) of the GNU General
 * Public License version 3, when you create a Related Module, this
 * Related Module is not considered as a part of the work and may be
 * distributed under the license agreement of your choice.
 * A "Related Module" means a set of sources files including their
 * documentation that, without modification of the Source Code, enables
 * supplementary functions or services in addition to those offered by
 * the Software.
 *
 * Rudder is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with Rudder.  If not, see <http://www.gnu.org/licenses/>.

 *
 *************************************************************************************
 */

package com.normation.rudder.ncf

import better.files.File
import cats.data.NonEmptyList
import com.normation.cfclerk.domain.TechniqueId
import com.normation.cfclerk.domain.TechniqueName
import com.normation.cfclerk.domain.TechniqueVersion
import com.normation.cfclerk.services.UpdateTechniqueLibrary
import com.normation.errors.*
import com.normation.rudder.domain.logger.TechniqueWriterLoggerPure
import com.normation.rudder.domain.logger.TimingDebugLoggerPure
import com.normation.rudder.ncf.eventlogs.AddEditorTechniqueDiff
import com.normation.rudder.ncf.eventlogs.ModifyEditorTechniqueDiff
import com.normation.rudder.repository.EventLogRepository
import com.normation.rudder.repository.xml.TechniqueArchiver
import com.normation.rudder.repository.xml.TechniqueFiles
import com.normation.rudder.tenants.ChangeContext
import com.normation.rudder.tenants.HasSecurityTag
import com.normation.rudder.tenants.SecurityTag
import com.normation.rudder.tenants.TenantTagLifecycle
import com.normation.utils.FileUtils
import com.normation.zio.currentTimeMillis
import com.softwaremill.quicklens.*
import java.nio.charset.Charset
import java.nio.charset.StandardCharsets
import java.nio.file.NoSuchFileException
import java.nio.file.Paths
import scala.jdk.CollectionConverters.*
import zio.*
import zio.json.yaml.*

/*
 * This service is in charge of writing an editor technique and it's related files.
 * This is a higher level api, that works at EditorTechnique level, and is able to generate all the low level stuff (calling rudderc if needed) like
 * metadata.xml, agent related files, etc
 */
trait TechniqueWriter {

  def deleteTechnique(
      techniqueName:    String,
      techniqueVersion: String,
      deleteDirective:  Boolean
  )(implicit cc: ChangeContext): IOResult[Unit]

  def writeTechniqueAndUpdateLib(
      technique: EditorTechnique
  )(implicit cc: ChangeContext): IOResult[EditorTechnique]

  // Write and commit all techniques files
  def writeTechnique(
      technique: EditorTechnique
  )(implicit cc: ChangeContext): IOResult[EditorTechnique]

  def writeTechniques(
      techniques: List[EditorTechnique]
  )(implicit cc: ChangeContext): IOResult[List[EditorTechnique]]

  /*
   * Write the files of a technique version as they are, delete the other files of that version, and commit.
   * The technique library is not reloaded.
   */
  def writeTechniqueFiles(technique: TechniqueVersionFiles)(implicit cc: ChangeContext): IOResult[Unit]
}

/*
 * A technique version given as the files of its directory, with paths relative to it, from an archive import.
 * `security` is the tag its descriptor (technique.yml or metadata.xml) declares: the files are written as they are,
 * so it is the tag the technique gets.
 */
final case class TechniqueVersionFiles(
    id:       TechniqueId,
    category: Chunk[String],
    security: Option[SecurityTag],
    files:    Chunk[(String, Array[Byte])]
)

object TechniqueVersionFiles {
  given HasSecurityTag[TechniqueVersionFiles] with {
    extension (a: TechniqueVersionFiles) {
      override def security:                                             Option[SecurityTag]   = a.security
      // a system technique is never written from files: the law decides on the stored technique when there is one
      override def isSystem:                                             Boolean               = false
      override def tenantTagLifecycle:                                   TenantTagLifecycle    = TenantTagLifecycle.Monotonic
      override def debugId:                                              String                = a.id.debugString
      override def updateSecurityContext(security: Option[SecurityTag]): TechniqueVersionFiles =
        a.modify(_.security).setTo(security)
    }
  }
}

/**
  * The implementation of that handles updating or creating the technique YAML file
  * which is kept on the file system. It delegates to other services for update and delete,
  * and archives to keep the file system up-to-date, and synces the global compilation state
  */
class TechniqueWriterImpl(
    archiver:                 TechniqueArchiver,
    techLibUpdate:            UpdateTechniqueLibrary,
    deleteService:            DeleteEditorTechnique,
    compiler:                 TechniqueCompiler,
    compilationStatusService: TechniqueCompilationSyncService,
    techniqueReader:          EditorTechniqueReader,
    actionLogger:             EventLogRepository,
    baseConfigRepoPath:       String // root of config repos
) extends TechniqueWriter {

  def deleteTechnique(
      techniqueName:    String,
      techniqueVersion: String,
      deleteDirective:  Boolean
  )(implicit cc: ChangeContext): IOResult[Unit] = {
    deleteService.deleteTechnique(techniqueName, techniqueVersion, deleteDirective)
  }

  def writeTechniqueAndUpdateLib(
      technique: EditorTechnique
  )(implicit cc: ChangeContext): IOResult[EditorTechnique] = {
    for {
      updated              <-
        compileArchiveTechnique(technique)
      (updatedTechnique, _) = updated
      _                    <-
        techLibUpdate
          .update()
          .toIO
          .chainError(s"An error occurred during technique update after files were created for ncf Technique ${technique.name}")
    } yield {
      updatedTechnique
    }
  }

  override def writeTechnique(
      technique: EditorTechnique
  )(implicit cc: ChangeContext): IOResult[EditorTechnique] = {
    compileArchiveTechnique(technique).map { case (t, _) => t }
  }

  /*
   * Each technique records its own compilation result in `compileArchiveTechnique`.
   * The global status is recomputed when the library is reloaded via `TechniqueReloadingCallbacks` -> `checkSyncAll`.
   */
  override def writeTechniques(
      techniques: List[EditorTechnique]
  )(implicit cc: ChangeContext): IOResult[List[EditorTechnique]] = {
    ZIO.foreach(techniques)(compileArchiveTechnique(_).map(_._1))
  }

  override def writeTechniqueFiles(technique: TechniqueVersionFiles)(implicit cc: ChangeContext): IOResult[Unit] = {
    val name = technique.id.serialize.split("/").toList
    for {
      dir  <- FileUtils.sanitizePath(File(baseConfigRepoPath) / "techniques", technique.category.toList ::: name)
      diff <- TechniqueWriterImpl.buildDiff(technique, dir)
      _    <- TechniqueWriterLoggerPure.trace(
                s"Deleting technique files for technique '${name}': ${diff.collect {
                    case ResourceFile(p, ResourceFileState.Deleted) => p
                  }.mkString(", ")}"
              )
      _    <- ZIO.foreachDiscard(diff) {
                case ResourceFile(p, ResourceFileState.Deleted) =>
                  IOResult.attempt(File(dir.pathAsString + "/" + p).delete()).catchSome {
                    case SystemError(_, _: NoSuchFileException) => ZIO.unit
                  }
                case _                                          => ZIO.unit
              }
      _    <- ZIO.foreachDiscard(technique.files) {
                case (p, bytes) =>
                  FileUtils.sanitizePath(dir, p).flatMap { f =>
                    IOResult.attempt {
                      // the technique, or the sub-directories of its resources, may not exist yet
                      f.parent.createDirectoryIfNotExists(createParents = true)
                      f.writeBytes(bytes.iterator)
                    }
                  }
              }
      _    <- archiver.saveTechnique(
                technique.id,
                technique.category,
                diff,
                cc.modId,
                cc.actor,
                cc.message.getOrElse(s"Committing technique '${name}' from archive")
              )
    } yield ()
  }

  ///// utility methods /////

  // Write and commit all techniques files
  def compileArchiveTechnique(
      technique: EditorTechnique
  )(implicit cc: ChangeContext): IOResult[(EditorTechnique, EditorTechniqueCompilationResult)] = {
    for {
      time_0                      <- currentTimeMillis
      existingTechnique           <- techniqueReader.getTechnique(technique.id, technique.version.value)
      time_1                      <- currentTimeMillis
      _                           <-
        TimingDebugLoggerPure.trace(s"writeTechnique: getting existing technique '${technique.name}' took ${time_1 - time_0}ms")
      _                           <- TechniqueWriterLoggerPure.debug(s"Writing technique '${technique.name}'")
      // Before writing down technique, set all resources to Untouched state, and remove Delete resources, was the cause of #17750
      updateResources              = technique.resources.collect {
                                       case r if r.state != ResourceFileState.Deleted => r.copy(state = ResourceFileState.Untouched)
                                     }
      techniqueWithResourceUpdated = technique.copy(resources = updateResources)

      _                <- TechniqueWriterImpl.writeYaml(techniqueWithResourceUpdated)(baseConfigRepoPath)
      time_2           <- currentTimeMillis
      _                <-
        TimingDebugLoggerPure.trace(s"writeTechnique: writing yaml for technique '${technique.name}' took ${time_2 - time_1}ms")
      compiled         <- compiler.compileTechnique(techniqueWithResourceUpdated)
      compilationResult = EditorTechniqueCompilationResult.from(techniqueWithResourceUpdated, compiled)
      _                <- compilationStatusService.syncOneCompilation(compilationResult)
      time_3           <- currentTimeMillis
      _                <- TimingDebugLoggerPure.trace(s"writeTechnique: compiling technique '${technique.name}' took ${time_3 - time_2}ms")
      id               <- TechniqueVersion.parse(technique.version.value).toIO.map(v => TechniqueId(TechniqueName(technique.id.value), v))
      // resources files are missing the "resources/" prefix
      resources         = technique.resources.map(r => ResourceFile("resources/" + r.path, r.state))
      _                <- archiver.saveTechnique(
                            id,
                            technique.category.split('/').toIndexedSeq,
                            Chunk.fromIterable(resources),
                            cc.modId,
                            cc.actor,
                            s"Committing technique ${technique.name}"
                          )
      time_4           <- currentTimeMillis
      _                <- TimingDebugLoggerPure.trace(s"writeTechnique: committing technique '${technique.name}' took ${time_4 - time_3}ms")
      _                <- TimingDebugLoggerPure.debug(s"writeTechnique: writing technique '${technique.name}' took ${time_4 - time_0}ms")
      time_5           <- currentTimeMillis
      _                <-
        TimingDebugLoggerPure.trace(s"writeTechnique: writing technique '${technique.name}' in cache took ${time_5 - time_4}ms")
      logged           <- existingTechnique match {
                            case Some(previous) =>
                              val diff = ModifyEditorTechniqueDiff(previous, techniqueWithResourceUpdated)
                              actionLogger.saveModifyEditorTechnique(
                                cc.modId,
                                principal = cc.actor,
                                modifyDiff = diff,
                                reason = cc.message,
                                securityTag = previous.security
                              )
                            case None           =>
                              val diff = AddEditorTechniqueDiff(technique)
                              actionLogger.saveAddEditorTechnique(
                                cc.modId,
                                principal = cc.actor,
                                addDiff = diff,
                                reason = cc.message
                              )
                          }
    } yield {
      (techniqueWithResourceUpdated, compilationResult)
    }
  }
}

object TechniqueWriterImpl {

  /*
   * The changes that writing `t` makes in its version directory `dir`: its files are new or modified, the other files
   * of `dir` are deleted. Everything is new when `dir` does not exist.
   */
  def buildDiff(t: TechniqueVersionFiles, dir: File): IOResult[Chunk[ResourceFile]] = {
    val written = t.files.map(_._1).toSet
    IOResult.attempt {
      // the files of `dir`, relative to it; the archive has no directories, only files
      val existing = {
        if (dir.exists) dir.collectChildren(!_.isDirectory).to(Chunk).map(f => dir.relativize(f).toString)
        else Chunk.empty
      }
      t.files.collect { case (p, _) if !existing.contains(p) => ResourceFile(p, ResourceFileState.New) } ++
      existing.map(p => ResourceFile(p, if (written.contains(p)) ResourceFileState.Modified else ResourceFileState.Deleted))
    }
  }

  /**
    * write the given EditorTechnique as YAML file in ${technique.path}/technique.yml
    * Returns the relative path to the technique YAML file from the baseConfigRepo
    */
  private[ncf] def writeYaml(technique: EditorTechnique)(basePath: String): IOResult[String] = {
    import com.normation.rudder.ncf.yaml.YamlTechniqueSerializer.*

    // response path needs a NEL, the path is not empty
    val metadataPath = NonEmptyList.ofInitLast(technique.path.iterator.asScala.toList.map(_.toString), TechniqueFiles.yaml)
    val res          = Paths.get(metadataPath.head, metadataPath.tail*).toString

    for {
      path    <- FileUtils.sanitizePath(File(basePath), metadataPath.toList)
      content <- technique.toYaml().toIO
      _       <- IOResult.attempt(s"An error occurred while creating yaml file for Technique '${technique.name}'") {
                   given Charset = StandardCharsets.UTF_8
                   val file      = path.createFileIfNotExists(createParents = true)
                   file.write(content)
                 }
    } yield {
      res
    }
  }
}
