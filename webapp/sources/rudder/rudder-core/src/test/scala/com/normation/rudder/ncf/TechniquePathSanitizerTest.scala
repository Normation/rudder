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
import com.normation.cfclerk.domain.TechniqueId
import com.normation.cfclerk.domain.TechniqueName
import com.normation.cfclerk.domain.TechniqueResourceIdByName
import com.normation.errors.*
import com.normation.inventory.domain.Version
import com.normation.rudder.TV
import com.normation.rudder.hooks.CmdResult
import com.normation.utils.FileUtils.FileError.OutsideBaseDir
import java.nio.file.Files
import org.junit.runner.RunWith
import zio.*
import zio.test.*
import zio.test.Assertion.*
import zio.test.junit.ZTestJUnitRunner

/*
 * Unit tests for `TechniquePathSanitizerImpl.resourceFile`: a resource name must designate a file strictly
 * inside the technique's `resources` directory, which may not exist yet.
 *
 * Each test gets its own configuration repository, in a random temporary directory:
 *
 *   <root>/outside.txt
 *   <root>/configuration-repository/techniques/ncf_techniques/my_technique/1.0/technique.yml
 *   <root>/configuration-repository/techniques/ncf_techniques/my_technique/1.0/resources/files/my_resource.txt
 *
 * The error messages contain the real path of the file, which is random: only the error type is asserted
 * (the messages are asserted in `DeleteTechniqueResourceTest`, on a fixed directory).
 */
@RunWith(classOf[ZTestJUnitRunner])
class TechniquePathSanitizerTest extends ZIOSpecDefault {

  override def spec: Spec[TestEnvironment & Scope, Any] = {
    suite("TechniquePathSanitizer.resourceFile")(
      test("gives the real name of the resource, relative to the resources directory, and its file") {
        for {
          setup      <- setUp
          normalized <- setup.resourceFile("files/./my_resource.txt")
          absolute   <- setup.resourceFile("/files/my_resource.txt")
        } yield {
          assertTrue(
            normalized.id == resourceId("files/my_resource.txt"),
            normalized.file.isSameFileAs(setup.resource("files/my_resource.txt")),
            absolute.id == resourceId("files/my_resource.txt")
          )
        }
      },
      test("accepts a resource of a technique without resources directory, without creating it") {
        for {
          setup    <- setUp
          _        <- IOResult.attempt(setup.resourcesDir.delete())
          resource <- setup.resourceFile("a/b/c/plop.txt")
          created  <- IOResult.attempt(setup.resourcesDir.exists)
        } yield {
          assertTrue(resource.id == resourceId("a/b/c/plop.txt"), !created)
        }
      },
      test("rejects a resource name going out of the resources directory, as a security error") {
        for {
          setup       <- setUp
          inTechnique <- setup.resourceFile("../technique.yml").exit
          outside     <- setup.resourceFile("../../../../../../outside.txt").exit
        } yield {
          assert(inTechnique)(fails(isSubtype[OutsideBaseDir](anything))) &&
          assert(outside)(fails(isSubtype[OutsideBaseDir](anything)))
        }
      },
      test("rejects a resource name going out of a resources directory which does not exist yet") {
        for {
          setup  <- setUp
          _      <- IOResult.attempt(setup.resourcesDir.delete())
          result <- setup.resourceFile("../technique.yml").exit
        } yield {
          assert(result)(fails(isSubtype[OutsideBaseDir](anything)))
        }
      },
      test("rejects a symlink pointing outside of the resources directory, as a security error") {
        for {
          setup       <- setUp
          _           <- IOResult.attempt {
                           Files.createSymbolicLink(setup.resource("outside").path, (setup.root / "outside.txt").path)
                           Files.createSymbolicLink(setup.resource("technique").path, (setup.techniqueDir / "technique.yml").path)
                         }
          outside     <- setup.resourceFile("outside").exit
          inTechnique <- setup.resourceFile("technique").exit
        } yield {
          assert(outside)(fails(isSubtype[OutsideBaseDir](anything))) &&
          assert(inTechnique)(fails(isSubtype[OutsideBaseDir](anything)))
        }
      },
      test("rejects a resource in a symlinked directory pointing outside of the resources directory") {
        // resources/dir -> <root>/outside: "dir/plop.txt" would be a file of <root>/outside, which does not exist yet
        for {
          setup  <- setUp
          _      <- IOResult.attempt {
                      val outside = (setup.root / "outside").createDirectories()
                      Files.createSymbolicLink(setup.resource("dir").path, outside.path)
                    }
          result <- setup.resourceFile("dir/plop.txt").exit
        } yield {
          assert(result)(fails(isSubtype[OutsideBaseDir](anything)))
        }
      },
      test("rejects a file of the technique when the resources directory is a symlink to the technique directory") {
        // resources -> <technique>: "technique.yml" would be <technique>/technique.yml
        for {
          setup  <- setUp
          _      <- IOResult.attempt {
                      setup.resourcesDir.delete()
                      Files.createSymbolicLink(setup.resourcesDir.path, setup.techniqueDir.path)
                    }
          result <- setup.resourceFile("technique.yml").exit
        } yield {
          assert(result)(fails(isSubtype[OutsideBaseDir](anything)))
        }
      },
      test("a symlink to a resource designates that resource") {
        for {
          setup    <- setUp
          _        <- IOResult.attempt(Files.createSymbolicLink(setup.resource("link").path, setup.resource("files").path))
          resource <- setup.resourceFile("link")
        } yield {
          assertTrue(resource.id == resourceId("files"))
        }
      },
      test("rejects a resource name designating the resources directory itself") {
        for {
          setup <- setUp
          empty <- setup.resourceFile("").exit
          dot   <- setup.resourceFile(".").exit
          up    <- setup.resourceFile("files/..").exit
        } yield {
          assert(empty)(fails(hasMessage("Resource name '' does not designate a file of the technique"))) &&
          assert(dot)(fails(hasMessage("Resource name '.' does not designate a file of the technique"))) &&
          assert(up)(fails(hasMessage("Resource name 'files/..' does not designate a file of the technique")))
        }
      },
      test("rejects a resource name which is not a valid path") {
        for {
          setup  <- setUp
          result <- setup.resourceFile("a\u0000b").exit
        } yield {
          assert(result)(fails(isSubtype[SystemError](hasMessage("Resource name 'a\u0000b' is not a valid path"))))
        }
      },
      test("rejects a technique unknown by the technique editor, or an invalid technique version") {
        val name = ResourceName("files/my_resource.txt")
        for {
          setup          <- setUp
          unknown        <- setup.sanitizer.resourceFile("other_technique", "1.0", name).exit
          unknownVersion <- setup.sanitizer.resourceFile("my_technique", "2.0", name).exit
          invalid        <- setup.sanitizer.resourceFile("my_technique", "1.0-SNAPSHOT", name).exit
        } yield {
          def notFound(id: String) = {
            fails(isSubtype[Inconsistency](hasMessage(s"Could not find technique '${id}' in the technique editor")))
          }
          assert(unknown)(notFound("other_technique/1.0")) &&
          assert(unknownVersion)(notFound("my_technique/2.0")) &&
          assert(invalid)(fails(isSubtype[Unexpected](anything)))
        }
      }
    )
  }

  private val techniqueId = TechniqueId(TechniqueName("my_technique"), TV("1.0"))

  private def resourceId(name: String): TechniqueResourceIdByName = TechniqueResourceIdByName(techniqueId, ResourceName(name))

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

  // the technique editor only knows `my_technique`
  private val techniqueReader: EditorTechniqueReader = new EditorTechniqueReader {
    override def readTechniquesMetadataFile: IOResult[ReadEditorTechnique]            = ???
    override def getMethodsMetadata:         IOResult[Map[BundleName, GenericMethod]] = ???
    override def updateMethodsMetadataFile:  IOResult[CmdResult]                      = ???

    override def getTechnique(id: BundleName, version: String): IOResult[Option[EditorTechnique]] =
      ZIO.succeed(if (id == technique.id && version == technique.version.value) Some(technique) else None)
  }

  final private case class TestSetUp(root: File, techniqueDir: File) {
    val sanitizer: TechniquePathSanitizer =
      new TechniquePathSanitizerImpl(techniqueReader, (root / "configuration-repository").pathAsString)

    // a resource of `my_technique`, as given by the user
    def resourceFile(name: String): IOResult[SanitizedTechniqueResource] =
      sanitizer.resourceFile(techniqueId.name.value, techniqueId.version.serialize, ResourceName(name))

    def resourcesDir: File = techniqueDir / "resources"

    def resource(path: String): File = resourcesDir / path
  }

  private val setUp: ZIO[Scope, RudderError, TestSetUp] = {
    ZIO.acquireRelease(IOResult.attempt {
      val root         = File.newTemporaryDirectory("rudder-test-technique-path-sanitizer-")
      val techniqueDir = root / "configuration-repository" / technique.path.toString
      (root / "outside.txt").createIfNotExists()
      (techniqueDir / "technique.yml").createIfNotExists(createParents = true)
      (techniqueDir / "resources" / "files" / "my_resource.txt").createIfNotExists(createParents = true)
      TestSetUp(root, techniqueDir)
    })(setup => ZIO.succeed(setup.root.delete(swallowIOExceptions = true)))
  }

  /*
   * Assert on the error message as reported to the API user (`msg`, not `fullMsg`)
   */
  private def hasMessage(expected: String): Assertion[RudderError] =
    hasField("msg", (e: RudderError) => e.msg, equalTo(expected))
}
