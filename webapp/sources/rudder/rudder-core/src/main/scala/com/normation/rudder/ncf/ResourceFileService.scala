/*
 *************************************************************************************
 * Copyright 2023 Normation SAS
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
import com.normation.errors
import com.normation.errors.IOResult
import com.normation.rudder.git.GitFindUtils
import com.normation.rudder.git.GitRepositoryProvider
import com.normation.utils.FileUtils
import zio.ZIO

/* Provide a Service to handle resource files of a Technique
 * And implementation based on file system and git is provided here
 */

object ResourceFileService {
  object Paths {
    val TECHNIQUEDIR = "techniques"
    val RESOURCESDIR = "resources"
    val WORKSPACEDIR = "workspace"
  }
}
trait ResourceFileService  {
  def getResources(technique: EditorTechnique): IOResult[List[ResourceFile]]
  // `resourcesPath` is the names of the directories from the root of the configuration repository
  def getResourcesFromDir(
      resourcesPath:    List[String],
      techniqueName:    String,
      techniqueVersion: String
  ): IOResult[List[ResourceFile]]
  def cloneResourcesFromTechnique(
      draftId:          String,
      techniqueId:      String,
      techniqueVersion: String,
      category:         String
  ): IOResult[Unit]
}
class GitResourceFileService(gitReposProvider: GitRepositoryProvider) extends ResourceFileService {
  import ResourceFileService.Paths.*

  private def techniqueResources(category: String, techniqueId: String, version: String): List[String] = {
    TECHNIQUEDIR :: EditorTechnique.categoryElements(category) ::: List(techniqueId, version, RESOURCESDIR)
  }

  def getResources(technique: EditorTechnique): ZIO[Any, errors.RudderError, List[ResourceFile]] = {
    getResourcesFromDir(
      techniqueResources(technique.category, technique.id.value, technique.version.value),
      technique.id.value,
      technique.version.value
    )

  }

  def getResourcesFromDir(
      resourcesPath:    List[String],
      techniqueName:    String,
      techniqueVersion: String
  ): ZIO[Any, errors.RudderError, List[ResourceFile]] = {

    def getAllFiles(resourceDir: File)(file: File): List[String] = {
      if (file.exists) {
        if (file.isRegularFile) {
          resourceDir.relativize(file).toString :: Nil
        } else {
          file.children.toList.flatMap(getAllFiles(resourceDir))
        }
      } else {
        Nil
      }
    }

    val gitPath = resourcesPath.mkString("/")

    import scala.jdk.CollectionConverters.*
    import ResourceFileState.*

    def toResource(resourcesPath: String)(fullPath: String, state: ResourceFileState): Option[ResourceFile] = {
      // workaround https://issues.rudder.io/issues/17977 - if the fullPath does not start by resourcePath,
      // it's a bug from jgit filtering: ignore that file
      val relativePath = fullPath.stripPrefix(s"${resourcesPath}/")
      if (relativePath == fullPath) None
      else Some(ResourceFile(relativePath, state))
    }
    for {
      resourceDir <- FileUtils.sanitizePath(gitReposProvider.rootDirectory, resourcesPath)
      status      <- GitFindUtils
                       .getStatus(gitReposProvider.git, List(gitPath))
                       .chainError(
                         s"Error when getting status of resource files of technique ${techniqueName}/${techniqueVersion}"
                       )
      allFiles    <- IOResult.attempt(s"Error when getting all resource files of technique ${techniqueName}/${techniqueVersion} ") {
                       getAllFiles(resourceDir)(resourceDir)
                     }
    } yield {

      val toResourceFixed = toResource(gitPath)

      // New files not added
      val added    = status.getUntracked.asScala.toList.flatMap(toResourceFixed(_, New))
      // Files modified and not added
      val modified = status.getModified.asScala.toList.flatMap(toResourceFixed(_, Modified))
      // Files deleted but not removed from git
      val removed  = status.getMissing.asScala.toList.flatMap(toResourceFixed(_, Deleted))

      val filesNotCommitted = modified ::: added ::: removed

      // We want to get all files from the resource directory and remove all added/modified/deleted files so we can have the list of all files not modified
      val untouched = allFiles.filterNot(f => filesNotCommitted.exists(_.path == f)).map(ResourceFile(_, Untouched))

      // Create a new list with all a
      filesNotCommitted ::: untouched
    }
  }

  override def cloneResourcesFromTechnique(
      draftId:          String,
      techniqueId:      String,
      techniqueVersion: String,
      category:         String
  ): IOResult[Unit] = {

    val root = gitReposProvider.rootDirectory

    for {
      techniqueDir <- FileUtils.sanitizePath(root, techniqueResources(category, techniqueId, techniqueVersion))
      // Maybe we are cloning resources of a draft
      draftDir     <- FileUtils.sanitizePath(root, List(WORKSPACEDIR, techniqueId, techniqueVersion, RESOURCESDIR))
      workspace    <- FileUtils.sanitizePath(root, List(WORKSPACEDIR, draftId, techniqueVersion))
      _            <-
        IOResult.attempt(
          s"An error occurred while copying resources of technique ${techniqueId}/${techniqueVersion} to a new draft technique ${draftId}"
        ) {
          List(techniqueDir, draftDir).find(_.exists).foreach { source =>
            workspace.createDirectoryIfNotExists(createParents = true)
            source.copyToDirectory(workspace)
          }
        }
    } yield ()
  }
}
