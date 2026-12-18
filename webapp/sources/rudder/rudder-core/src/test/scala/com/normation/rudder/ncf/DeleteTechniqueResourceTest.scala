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
import com.normation.cfclerk.domain.RootTechniqueCategory
import com.normation.cfclerk.domain.RootTechniqueCategoryId
import com.normation.cfclerk.domain.SubTechniqueCategory
import com.normation.cfclerk.domain.Technique
import com.normation.cfclerk.domain.TechniqueCategory
import com.normation.cfclerk.domain.TechniqueCategoryId
import com.normation.cfclerk.domain.TechniqueCategoryMetadata
import com.normation.cfclerk.domain.TechniqueId
import com.normation.cfclerk.domain.TechniqueName
import com.normation.cfclerk.domain.TechniqueResourceId
import com.normation.cfclerk.domain.TechniqueResourceIdByName
import com.normation.cfclerk.domain.TechniqueVersion
import com.normation.cfclerk.services.TechniqueRepository
import com.normation.cfclerk.services.TechniquesInfo
import com.normation.errors.*
import com.normation.eventlog.EventActor
import com.normation.eventlog.ModificationId
import com.normation.rudder.TV
import com.normation.rudder.repository.xml.TechniqueArchiver
import com.normation.rudder.tenants.ChangeContext
import com.normation.utils.FileUtils.FileError.OutsideBaseDir
import java.io.InputStream
import java.nio.file.Files
import org.junit.runner.RunWith
import scala.collection.SortedSet
import zio.*
import zio.syntax.*
import zio.test.*
import zio.test.Assertion.*
import zio.test.junit.ZTestJUnitRunner

/*
 * Unit tests for `DeleteTechniqueResourceImpl.deleteResource`, in particular its protection against
 * path traversal: a resource name must designate a file strictly inside the technique's
 * `resources` directory.
 *
 * Each test gets its own configuration repository in its own directory, so that tests can run in parallel:
 *
 *   /tmp/rudder-test-delete-technique-resource/<test>/outside.txt
 *   /tmp/rudder-test-delete-technique-resource/<test>/configuration-repository/techniques/ncf_techniques/my_technique/1.0/technique.yml
 *   /tmp/rudder-test-delete-technique-resource/<test>/configuration-repository/techniques/ncf_techniques/my_technique/1.0/resources/files/my_resource.txt
 *
 * The directory is fixed (not a random temporary one) so that the expected error messages, which
 * contain the real path of the file, can be fully hardcoded.
 *
 * No git is involved: the archiver is an in-memory mock that only records what it was asked to commit.
 */
@RunWith(classOf[ZTestJUnitRunner])
class DeleteTechniqueResourceTest extends ZIOSpecDefault {

  override def spec: Spec[TestEnvironment & Scope, Any] = {
    suite("DeleteTechniqueResource.deleteResource")(
      test("rejects a resource name going up into the technique directory, as a security error") {
        for {
          setup    <- setUp("inside-technique")
          result   <- setup.underTest.deleteResource(resourceId(ResourceName("../technique.yml"))).exit
          kept     <- IOResult.attempt((setup.techniqueDir / "technique.yml").exists)
          archived <- setup.archived.get
        } yield {
          assert(result)(
            fails(
              isSubtype[OutsideBaseDir](
                hasMessage(
                  "Unauthorized access to file technique.yml (real path: /tmp/rudder-test-delete-technique-resource/inside-technique/configuration-repository/techniques/ncf_techniques/my_technique/1.0/technique.yml)"
                )
              )
            )
          ) &&
          assertTrue(kept, archived.isEmpty)
        }
      },
      test("rejects a resource name going out of the configuration repository, as a security error") {
        for {
          setup    <- setUp("outside-config-repo")
          result   <- setup.underTest.deleteResource(resourceId(ResourceName("../../../../../../outside.txt"))).exit
          kept     <- IOResult.attempt((setup.root / "outside.txt").exists)
          archived <- setup.archived.get
        } yield {
          assert(result)(
            fails(
              isSubtype[OutsideBaseDir](
                hasMessage(
                  "Unauthorized access to file outside.txt (real path: /tmp/rudder-test-delete-technique-resource/outside-config-repo/outside.txt)"
                )
              )
            )
          ) &&
          assertTrue(kept, archived.isEmpty)
        }
      },
      test("rejects a resource name designating the resources directory itself") {
        for {
          setup    <- setUp("resources-dir")
          result   <- setup.underTest.deleteResource(resourceId(ResourceName("files/.."))).exit
          kept     <- IOResult.attempt(setup.resource("files/my_resource.txt").exists)
          archived <- setup.archived.get
        } yield {
          assert(result)(
            fails(
              isSubtype[Inconsistency](
                hasMessage("Resource name 'files/..' does not designate a file of the technique")
              )
            )
          ) &&
          assertTrue(kept, archived.isEmpty)
        }
      },
      test("deletes a resource inside the technique resources directory and archives the deletion") {
        val id = resourceId(ResourceName("files/my_resource.txt"))
        for {
          setup    <- setUp("nominal")
          _        <- setup.underTest.deleteResource(id)
          kept     <- IOResult.attempt(setup.resource("files/my_resource.txt").exists)
          archived <- setup.archived.get
        } yield {
          assertTrue(!kept, archived == List(id))
        }
      },
      test("deletes and archives a resource given with a non normalized name, under its normalized name") {
        for {
          setup    <- setUp("normalized")
          _        <- setup.underTest.deleteResource(resourceId(ResourceName("files/./my_resource.txt")))
          kept     <- IOResult.attempt(setup.resource("files/my_resource.txt").exists)
          archived <- setup.archived.get
        } yield {
          assertTrue(!kept, archived == List(resourceId(ResourceName("files/my_resource.txt"))))
        }
      },
      test("rejects a symlink pointing outside of the resources directory, as a security error") {
        /*
         * <test>/
         * ├── outside.txt
         * └── configuration-repository/techniques/ncf_techniques/my_technique/1.0/
         *     └── resources/
         *         ├── files/my_resource.txt
         *         └── link -> <test>/outside.txt
         *
         * "link" looks harmless, but its real path is outside of the resources directory: refused.
         */
        for {
          setup    <- setUp("symlink-outside")
          _        <- IOResult.attempt(Files.createSymbolicLink(setup.resource("link").path, (setup.root / "outside.txt").path))
          result   <- setup.underTest.deleteResource(resourceId(ResourceName("link"))).exit
          kept     <- IOResult.attempt((setup.root / "outside.txt").exists)
          archived <- setup.archived.get
        } yield {
          assert(result)(
            fails(
              isSubtype[OutsideBaseDir](
                hasMessage(
                  "Unauthorized access to file link (real path: /tmp/rudder-test-delete-technique-resource/symlink-outside/outside.txt)"
                )
              )
            )
          ) &&
          assertTrue(kept, archived.isEmpty)
        }
      },
      test("deletes a directory containing a symlink without deleting the symlink target") {
        /*
         * <test>/
         * ├── outside.txt
         * └── configuration-repository/techniques/ncf_techniques/my_technique/1.0/
         *     └── resources/
         *         └── files/
         *             ├── my_resource.txt
         *             └── link -> <test>/outside.txt
         *
         * "files" is deleted with all its content, but symlinks inside it are not followed:
         * the link is deleted, not its target.
         */
        for {
          setup           <- setUp("symlink-in-directory")
          _               <- IOResult.attempt(Files.createSymbolicLink(setup.resource("files/link").path, (setup.root / "outside.txt").path))
          _               <- setup.underTest.deleteResource(resourceId(ResourceName("files")))
          directoryDelete <- IOResult.attempt(!setup.resource("files").exists)
          targetKept      <- IOResult.attempt((setup.root / "outside.txt").exists)
        } yield {
          assertTrue(directoryDelete, targetKept)
        }
      },
      test("a symlink to a resource designates that resource: the target is deleted and archived") {
        /*
         * <test>/
         * └── configuration-repository/techniques/ncf_techniques/my_technique/1.0/
         *     └── resources/
         *         ├── files/my_resource.txt
         *         └── link -> resources/files
         *
         * "link" is resolved by `ResourceName.sanitize` to "files", which is inside the resources directory:
         * "files" is deleted and archived, the link is left dangling.
         */
        for {
          setup    <- setUp("symlink-inside")
          _        <- IOResult.attempt(Files.createSymbolicLink(setup.resource("link").path, setup.resource("files").path))
          _        <- setup.underTest.deleteResource(resourceId(ResourceName("link")))
          kept     <- IOResult.attempt(setup.resource("files").exists)
          archived <- setup.archived.get
        } yield {
          assertTrue(!kept, archived == List(resourceId(ResourceName("files"))))
        }
      },
      test("is idempotent: deleting a resource that does not exist succeeds") {
        val id = resourceId(ResourceName("files/does_not_exist.txt"))
        for {
          setup    <- setUp("not-existing")
          _        <- setup.underTest.deleteResource(id)
          archived <- setup.archived.get
        } yield {
          assertTrue(archived == List(id))
        }
      }
    )
  }

  implicit private val changeContext: ChangeContext = ChangeContext.newForRudder()

  private val techniqueId = TechniqueId(TechniqueName("my_technique"), TV("1.0"))

  private def resourceId(name: ResourceName): TechniqueResourceIdByName = TechniqueResourceIdByName(techniqueId, name)

  final private case class TestSetUp(
      root:         File,
      techniqueDir: File,
      underTest:    DeleteTechniqueResource,
      archived:     Ref[List[TechniqueResourceIdByName]]
  ) {
    def resource(path: String): File = techniqueDir / "resources" / path
  }

  /*
   * Assert on the error message as reported to the API user (`msg`, not `fullMsg`)
   */
  private def hasMessage(expected: String): Assertion[RudderError] =
    hasField("msg", (e: RudderError) => e.msg, equalTo(expected))

  /*
   * `testDir` must be unique per test: tests run in parallel. Leftovers of a previous interrupted
   * run are removed before the configuration repository is created.
   */
  private def setUp(testDir: String): ZIO[Scope, RudderError, TestSetUp] = {
    for {
      root        <- ZIO.acquireRelease(IOResult.attempt {
                       val dir = File("/tmp/rudder-test-delete-technique-resource") / testDir
                       dir.delete(swallowIOExceptions = true)
                       dir.createDirectories()
                     })(dir => ZIO.succeed(dir.delete(swallowIOExceptions = true)))
      configRepo   = root / "configuration-repository"
      techniqueDir =
        configRepo / "techniques" / ncfTechniques.id.name.value / techniqueId.name.value / techniqueId.version.toString
      _           <- IOResult.attempt {
                       (root / "outside.txt").write("must not be deleted")
                       (techniqueDir / "technique.yml").createIfNotExists(createParents = true).write("id: my_technique")
                       (techniqueDir / "resources" / "files" / "my_resource.txt").createIfNotExists(createParents = true).write("resource")
                     }
      archived    <- Ref.make(List.empty[TechniqueResourceIdByName])
    } yield {
      val underTest = {
        new DeleteTechniqueResourceImpl(
          new RecordingTechniqueArchiver(archived),
          new InMemoryTechniqueRepository(),
          configRepo.pathAsString
        )
      }
      TestSetUp(root, techniqueDir, underTest, archived)
    }
  }

  /////////////////////////////////////////////////////////////////////////////////////////////////
  // Mocks
  /////////////////////////////////////////////////////////////////////////////////////////////////

  private lazy val rootCategory: RootTechniqueCategory =
    RootTechniqueCategory(name = "Root", description = "", isSystem = false, security = None)

  private lazy val ncfTechniques: SubTechniqueCategory = SubTechniqueCategory(
    RootTechniqueCategoryId / "ncf_techniques",
    name = "User techniques",
    description = "",
    isSystem = false,
    security = None
  )

  /*
   * Knows a single technique, `my_technique`, in category `/ncf_techniques`: just enough to
   * compute the technique categories breadcrumb.
   */
  private class InMemoryTechniqueRepository() extends TechniqueRepository {
    override def getParentTechniqueCategory_forTechnique(id: TechniqueId): IOResult[TechniqueCategory] = {
      if (id == techniqueId) ncfTechniques.succeed
      else Inconsistency(s"Unknown technique '${id.serialize}'").fail
    }
    override def getTechniqueCategory(id: TechniqueCategoryId):            IOResult[TechniqueCategory] = {
      id match {
        case RootTechniqueCategoryId    => rootCategory.succeed
        case x if x == ncfTechniques.id => ncfTechniques.succeed
        case x                          => Inconsistency(s"Unknown technique category '${x.toString}'").fail
      }
    }

    override def getMetadataContent[T](techniqueId: TechniqueId)(useIt: Option[InputStream] => IOResult[T]): IOResult[T] = ???
    override def getTemplateContent[T](techniqueResourceId: TechniqueResourceId)(
        useIt: Option[InputStream] => IOResult[T]
    ): IOResult[T] = ???
    override def getFileContent[T](techniqueResourceId: TechniqueResourceId)(
        useIt: Option[InputStream] => IOResult[T]
    ): IOResult[T] = ???
    override def getTechniquesInfo(): TechniquesInfo = ???
    override def getAll(): Map[TechniqueId, Technique] = ???
    override def get(techniqueId:                      TechniqueId):      Option[Technique]                = ???
    override def getLastTechniqueByName(techniqueName: TechniqueName):    Option[Technique]                = ???
    override def getByIds(techniqueIds:                Seq[TechniqueId]): Seq[Technique]                   = ???
    override def getTechniqueVersions(name:            TechniqueName):    SortedSet[TechniqueVersion]      = ???
    override def getByName(name:                       TechniqueName):    Map[TechniqueVersion, Technique] = ???
    override def getTechniqueLibrary: RootTechniqueCategory                       = ???
    override def getAllCategories:    Map[TechniqueCategoryId, TechniqueCategory] = ???
  }

  /*
   * Does not touch git: only records the resources whose deletion it was asked to commit.
   */
  private class RecordingTechniqueArchiver(archived: Ref[List[TechniqueResourceIdByName]]) extends TechniqueArchiver {
    override def deleteResource(
        techniqueId: TechniqueId,
        resourceId:  TechniqueResourceIdByName,
        categories:  Seq[String],
        modId:       ModificationId,
        committer:   EventActor,
        msg:         String
    ): IOResult[Unit] = archived.update(_ :+ resourceId)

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
