/*
 *************************************************************************************
 * Copyright 2026 Normation SAS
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
import com.normation.cfclerk.domain.ResourceName
import com.normation.cfclerk.domain.Technique
import com.normation.cfclerk.domain.TechniqueCategoryId
import com.normation.cfclerk.domain.TechniqueCategoryMetadata
import com.normation.cfclerk.domain.TechniqueId
import com.normation.cfclerk.domain.TechniqueName
import com.normation.cfclerk.domain.TechniqueResourceIdByName
import com.normation.errors.*
import com.normation.eventlog.EventActor
import com.normation.eventlog.ModificationId
import com.normation.inventory.domain.Version
import com.normation.rudder.TV
import com.normation.rudder.hooks.CmdResult
import com.normation.rudder.repository.xml.TechniqueArchiver
import com.normation.rudder.tenants.ChangeContext
import java.nio.file.Files
import org.junit.runner.RunWith
import zio.*
import zio.test.*
import zio.test.Assertion.*
import zio.test.junit.ZTestJUnitRunner

/*
 * Unit tests for `CreateTechniqueResourceImpl.createResource`: the resource file is really written.
 *
 * Why this test: it is the only one that writes a resource on the file system. The REST tests
 * (`api_techniques.yml`) use a mock `createResource` which writes nothing, so without this test nothing
 * checks the written content, the created directories or the overwrite of an existing resource.
 *
 * Whether a resource name stays inside the technique (path traversal, symlinks...) is not tested here: it is
 * decided by `TechniquePathSanitizer`, before the service is called, and tested in `TechniquePathSanitizerTest`.
 * The resource is sanitized here only to get a `SanitizedTechniqueResource`, as the API does.
 * What is tested here is that the name is a valid name for a resource file (control characters, git files...).
 *
 * Each test gets its own configuration repository, in a random temporary directory:
 *
 *   <root>/configuration-repository/techniques/ncf_techniques/my_technique/1.0/technique.yml
 *   <root>/configuration-repository/techniques/ncf_techniques/my_technique/1.0/resources/files/my_resource.txt
 *
 * No git is involved: the archiver only records the commits it is asked for.
 */
@RunWith(classOf[ZTestJUnitRunner])
class CreateTechniqueResourceTest extends ZIOSpecDefault {

  // not valid UTF-8, with a NUL and a line feed, then "plop": the content must be written as is
  private val content: Array[Byte] = Array[Byte](0, 1, 10, -1, -2, 112, 108, 111, 112)

  override def spec: Spec[TestEnvironment & Scope, Any] = {
    suite("CreateTechniqueResource.createResource")(
      test("creates a resource and its missing parent directories, with the exact content, and commits it") {
        for {
          setup     <- setUp
          _         <- setup.create(ResourceName("a/b/c/plop.txt"), content)
          written   <- IOResult.attempt(setup.resource("a/b/c/plop.txt").byteArray)
          committed <- setup.committed.get
        } yield {
          assertTrue(written.sameElements(content)) &&
          assertTrue(
            committed == List(
              Commit(
                "my_technique/1.0/resources/a/b/c/plop.txt",
                Seq("ncf_techniques"),
                "Creating resource 'my_technique/1.0/resources/a/b/c/plop.txt'"
              )
            )
          )
        }
      },
      test("creates the resources directory of a technique which has none") {
        for {
          setup   <- setUp
          _       <- IOResult.attempt((setup.techniqueDir / "resources").delete())
          _       <- setup.create(ResourceName("plop.txt"), content)
          written <- IOResult.attempt(setup.resource("plop.txt").byteArray)
        } yield {
          assertTrue(written.sameElements(content))
        }
      },
      test("replaces the content of an existing resource, and commits it") {
        for {
          setup     <- setUp
          _         <- setup.create(ResourceName("files/my_resource.txt"), content)
          written   <- IOResult.attempt(setup.resource("files/my_resource.txt").byteArray)
          committed <- setup.committed.get
        } yield {
          assertTrue(written.sameElements(content)) &&
          assertTrue(committed.map(_.path) == List("my_technique/1.0/resources/files/my_resource.txt"))
        }
      },
      test("writes a resource given with a non normalized name at its normalized place") {
        for {
          setup   <- setUp
          _       <- setup.create(ResourceName("a/./b/../plop.txt"), content)
          written <- IOResult.attempt(setup.resource("a/plop.txt").byteArray)
        } yield {
          assertTrue(written.sameElements(content))
        }
      },
      test("fails when the resource is an existing directory, which is kept, and commits nothing") {
        for {
          setup     <- setUp
          result    <- setup.create(ResourceName("files"), content).exit
          kept      <- read(setup.resource("files/my_resource.txt"))
          committed <- setup.committed.get
        } yield {
          assert(result)(
            fails(isSubtype[SystemError](hasMessage("Error when writing resource 'my_technique/1.0/resources/files'")))
          ) &&
          assertTrue(kept == "resource") &&
          assertTrue(committed.isEmpty)
        }
      },
      test("does not write through a broken symlink, whose target could be anywhere") {
        /*
         * resources/link -> <root>/outside.txt, which does not exist: the sanitizer can not resolve the link,
         * so it is the service which must not follow it, else <root>/outside.txt would be created.
         */
        for {
          setup     <- setUp
          _         <- IOResult.attempt(Files.createSymbolicLink(setup.resource("link").path, (setup.root / "outside.txt").path))
          result    <- setup.create(ResourceName("link"), content).exit
          created   <- IOResult.attempt((setup.root / "outside.txt").exists)
          committed <- setup.committed.get
        } yield {
          assert(result)(
            fails(isSubtype[SystemError](hasMessage("Error when writing resource 'my_technique/1.0/resources/link'")))
          ) &&
          assertTrue(!created) &&
          assertTrue(committed.isEmpty)
        }
      },
      test("rejects a name which is not a valid resource file name, checked on its real name, and writes and commits nothing") {
        def invalid(expected: String) = fails(isSubtype[Inconsistency](hasMessage(expected)))
        val gitFiles = "(.git, .gitignore, .gitattributes, .gitmodules)"
        for {
          setup         <- setUp
          lineFeed      <- setup.create(ResourceName("a\nb"), content).exit
          control       <- setup.create(ResourceName("a\u0001b"), content).exit
          backslash     <- setup.create(ResourceName("a\\b"), content).exit
          git           <- setup.create(ResourceName("a/.git/config"), content).exit
          gitUpperCase  <- setup.create(ResourceName(".GIT"), content).exit
          gitNormalized <- setup.create(ResourceName("a/../.gitignore"), content).exit
          github        <- setup.create(ResourceName("a/.github/x"), content).exit
          written       <- IOResult.attempt((setup.techniqueDir / "resources").list.map(_.name).toList.sorted)
          committed     <- setup.committed.get
        } yield {
          assert(lineFeed)(invalid("Resource name must not contain a control character")) &&
          assert(control)(invalid("Resource name must not contain a control character")) &&
          assert(backslash)(invalid("Resource name 'a\\b' must not contain '\\'")) &&
          assert(git)(invalid(s"Resource name 'a/.git/config' must not contain a git file or directory ${gitFiles}")) &&
          assert(gitUpperCase)(invalid(s"Resource name '.GIT' must not contain a git file or directory ${gitFiles}")) &&
          // the message gives the real name of the resource
          assert(gitNormalized)(invalid(s"Resource name '.gitignore' must not contain a git file or directory ${gitFiles}")) &&
          assert(github)(succeeds(anything)) &&
          // only `files` (from the set up) and `a` (for "a/.github/x") were created
          assertTrue(written == List("a", "files")) &&
          // only the valid one is committed
          assertTrue(committed.map(_.path) == List("my_technique/1.0/resources/a/.github/x"))
        }
      }
    )
  }

  private val techniqueId = TechniqueId(TechniqueName("my_technique"), TV("1.0"))

  // `my_technique` in the technique editor: its path gives the technique directory to the sanitizer
  private val technique: EditorTechnique = EditorTechnique(
    BundleName(techniqueId.name.value),
    new Version(techniqueId.version.toString),
    techniqueId.name.value,
    "ncf_techniques",
    Seq.empty,
    "",
    "",
    Seq.empty,
    Seq.empty,
    Map.empty,
    None
  )

  // what the service asked the archiver to commit
  final private case class Commit(path: String, categories: Seq[String], msg: String)

  implicit private val changeContext: ChangeContext = ChangeContext.newForRudder()

  final private case class TestSetUp(root: File, techniqueDir: File, committed: Ref[List[Commit]]) {
    private val underTest: CreateTechniqueResource = new CreateTechniqueResourceImpl(new RecordingTechniqueArchiver(committed))
    private val sanitizer: TechniquePathSanitizer  =
      new TechniquePathSanitizerImpl(techniqueReader, (root / "configuration-repository").pathAsString)

    def resource(path: String): File = techniqueDir / "resources" / path

    // as the API: the resource name given by the user is sanitized, then the resource is created
    def create(name: ResourceName, content: Array[Byte]): IOResult[Unit] = {
      sanitizer
        .resourceFile(techniqueId.name.value, techniqueId.version.serialize, name)
        .flatMap(underTest.createResource(_, content))
    }
  }

  private val setUp: ZIO[Scope, RudderError, TestSetUp] = {
    ZIO.acquireRelease(for {
      committed <- Ref.make(List.empty[Commit])
      setup     <- IOResult.attempt {
                     val root         = File.newTemporaryDirectory("rudder-test-create-technique-resource-")
                     val techniqueDir = root / "configuration-repository" / technique.path.toString
                     (techniqueDir / "technique.yml").createIfNotExists(createParents = true).write("id: my_technique")
                     (techniqueDir / "resources" / "files" / "my_resource.txt")
                       .createIfNotExists(createParents = true)
                       .write("resource")
                     TestSetUp(root, techniqueDir, committed)
                   }
    } yield setup)(setup => ZIO.succeed(setup.root.delete(swallowIOExceptions = true)))
  }

  /*
   * Assert on the error message as reported to the API user (`msg`, not `fullMsg`)
   */
  private def hasMessage(expected: String): Assertion[RudderError] =
    hasField("msg", (e: RudderError) => e.msg, equalTo(expected))

  /*
   * The error message is explicit: `IOResult.attempt(file.contentAsString)` would take the content,
   * a `String`, for the error message of `attempt(error: String)(effect)`.
   */
  private def read(file: File): IOResult[String] =
    IOResult.attempt(s"Error when reading '${file}'")(file.contentAsString)

  /////////////////////////////////////////////////////////////////////////////////////////////////
  // Mocks
  /////////////////////////////////////////////////////////////////////////////////////////////////

  // the technique editor only knows `my_technique`
  private val techniqueReader: EditorTechniqueReader = new EditorTechniqueReader {
    override def readTechniquesMetadataFile: IOResult[ReadEditorTechnique]            = ???
    override def getMethodsMetadata:         IOResult[Map[BundleName, GenericMethod]] = ???
    override def updateMethodsMetadataFile:  IOResult[CmdResult]                      = ???

    override def getTechnique(id: BundleName, version: String): IOResult[Option[EditorTechnique]] =
      ZIO.succeed(if (id == technique.id && version == technique.version.value) Some(technique) else None)
  }

  /*
   * Does not touch git: only records the resources whose commit it was asked for.
   */
  private class RecordingTechniqueArchiver(committed: Ref[List[Commit]]) extends TechniqueArchiver {
    override def saveResource(
        resourceId: TechniqueResourceIdByName,
        categories: Seq[String],
        modId:      ModificationId,
        committer:  EventActor,
        msg:        String
    ): IOResult[Unit] = committed.update(_ :+ Commit(resourceId.fileSystemPath, categories, msg))

    override def deleteResource(
        techniqueId: TechniqueId,
        resourceId:  TechniqueResourceIdByName,
        categories:  Seq[String],
        modId:       ModificationId,
        committer:   EventActor,
        msg:         String
    ): IOResult[Unit] = ???
    override def deleteTechnique(
        techniqueId: TechniqueId,
        categories:  Seq[String],
        modId:       ModificationId,
        committer:   EventActor,
        msg:         String
    ): IOResult[Unit] = ???
    override def deleteCategoryRecursively(
        categoryId: TechniqueCategoryId,
        modId:      ModificationId,
        committer:  EventActor,
        msg:        String
    ): IOResult[Unit] = ???
    override def saveTechnique(
        techniqueId:     TechniqueId,
        categories:      Seq[String],
        resourcesStatus: Chunk[ResourceFile],
        modId:           ModificationId,
        committer:       EventActor,
        msg:             String
    ): IOResult[Unit] = ???
    override def saveTechniqueCategory(
        categories: Seq[String],
        metadata:   TechniqueCategoryMetadata,
        modId:      ModificationId,
        committer:  EventActor,
        msg:        String
    ): IOResult[Unit] = ???
    override def updateTechniqueCategoryRecursively(
        category:  TechniqueCategoryId,
        modId:     ModificationId,
        committer: EventActor,
        msg:       String
    ): IOResult[Unit] = ???
    override def parseTechnique(techniqueId: TechniqueId, techniquePath: File): IOResult[Technique] = ???
  }
}
