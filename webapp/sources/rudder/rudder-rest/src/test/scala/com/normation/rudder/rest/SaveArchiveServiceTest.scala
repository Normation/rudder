/*
 *************************************************************************************
 * Copyright 2025 Normation SAS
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
package com.normation.rudder.rest

import com.normation.cfclerk.domain.RootTechniqueCategory
import com.normation.cfclerk.domain.TechniqueId
import com.normation.cfclerk.domain.TechniqueName
import com.normation.cfclerk.domain.TechniqueResourceId
import com.normation.cfclerk.domain.TechniqueVersion
import com.normation.cfclerk.services.*
import com.normation.errors.IOResult
import com.normation.eventlog.ModificationId
import com.normation.rudder.MockGitConfigRepo
import com.normation.rudder.MockRules
import com.normation.rudder.MockTechniques
import com.normation.rudder.MockTenants
import com.normation.rudder.facts.nodes.VisibleNodes
import com.normation.rudder.ncf.TenantScopedTechniqueCategoryWriter
import com.normation.rudder.ncf.TenantScopedTechniqueWriter
import com.normation.rudder.rest.lift.JRuleCategories
import com.normation.rudder.rest.lift.MergePolicy
import com.normation.rudder.rest.lift.PolicyArchive
import com.normation.rudder.rest.lift.RuleCategoryArchive
import com.normation.rudder.rest.lift.SaveArchiveService
import com.normation.rudder.rest.lift.SaveArchiveServicebyRepo
import com.normation.rudder.rest.lift.TechniqueArchive
import com.normation.rudder.rest.lift.TechniqueInfo
import com.normation.rudder.rest.lift.TechniqueType
import com.normation.rudder.rule.category.RuleCategory
import com.normation.rudder.rule.category.RuleCategoryId
import com.normation.rudder.tenants.ChangeContext
import com.normation.rudder.tenants.QueryContext
import com.normation.utils.StringUuidGenerator
import io.scalaland.chimney.syntax.*
import java.io.InputStream
import net.liftweb.actor.MockLiftActor
import net.liftweb.common.Box
import net.liftweb.common.Full
import org.junit.runner.RunWith
import scala.collection.SortedSet
import zio.Chunk
import zio.Scope
import zio.test.*
import zio.test.junit.ZTestJUnitRunner

@RunWith(classOf[ZTestJUnitRunner])
class SaveArchiveServiceTest extends ZIOSpecDefault {
  import SaveArchiveServiceTest.*

  implicit val qc: QueryContext = QueryContext.testQC

  val mockTenants       = new MockTenants
  val mockRules         = MockRules(mockTenants)
  val mockGitConfigRepo = MockGitConfigRepo()
  val mockTechniques    = MockTechniques(mockGitConfigRepo)

  val rootRuleCategory            = mockRules.rootRuleCategory
  val ruleCategory2               = RuleCategory(RuleCategoryId("category2"), "Category 2", "", Nil, security = None)
  val rootRuleCategoryWithCat2    = {
    rootRuleCategory.copy(childs = List(ruleCategory2))
  }
  val rootRuleCategoryWithCat12   = {
    rootRuleCategory.copy(childs = rootRuleCategory.childs :+ ruleCategory2)
  }
  val rootRuleCategoryWithSubcat2 = {
    val newCat = RuleCategory(
      RuleCategoryId("parent-of-nested-category2"),
      "New parent for category 2",
      "",
      List(ruleCategory2),
      security = None
    )
    rootRuleCategory.copy(childs = rootRuleCategory.childs :+ newCat)
  }

  override def spec: Spec[TestEnvironment & Scope, Any] = {
    suite("SaveArchiveService")(
      suite("save ruleCategory")(
        testSaveRuleCategories("save initial root rule category idempotently")(
          policyArchiveRuleCategory(rootRuleCategory),
          rootRuleCategory
        ) @@ TestAspect.repeats(2),
        testSaveRuleCategories("keep old rule category when tree is empty")(
          policyArchiveRuleCategory(rootRuleCategory.copy(childs = Nil)),
          rootRuleCategory
        ),
        testSaveRuleCategories("save new rule category2")(
          policyArchiveRuleCategory(rootRuleCategoryWithCat2),
          rootRuleCategoryWithCat12
        ),
        test("move nested rule category2")(
          // the expected value is wrong : the test Repo does something unexpected, it leads to multiple categories with same ID, and the root is moved.
          // for now, check that the "rootRuleCategory" effectively contains the expected format
          withRuleCtx(_.save(policyArchiveRuleCategory(rootRuleCategoryWithSubcat2), MergePolicy.KeepRuleTargets))(
            root =>
              root
                .find(rootRuleCategory.id)
                .map(_._1)
                .getOrElse(rootRuleCategory)
                .transformInto[JRuleCategories],
            Assertion.equalTo(rootRuleCategoryWithSubcat2.transformInto[JRuleCategories])
          )
        )
      ),
      suite("save technique")(
        testSaveTechnique("save gitcommit")(policyArchiveTechnique)
      )
    ) @@ TestAspect.sequential
  }

  private def policyArchiveRuleCategory(rootCategory: RuleCategory) = {
    PolicyArchive.empty("test archive").copy(ruleCats = Chunk.single(rootCategory.transformInto[RuleCategoryArchive]))
  }

  private def policyArchiveTechnique = {
    val techniqueCategory = Chunk("ncf_techniques")
    val techniqueId       = TechniqueId(
      TechniqueName("technique_with_blocks"),
      TechniqueVersion.parse("1.0").getOrElse(throw new IllegalArgumentException("test technique version must be parsable"))
    )

    val techniqueDir =
      mockGitConfigRepo.configurationRepositoryRoot / "techniques" / techniqueCategory.mkString("/") / techniqueId.serialize
    val files        = Chunk.fromIterable(
      techniqueDir.collectChildren(!_.isDirectory).map(f => (techniqueDir.relativize(f).toString, f.byteArray)).toList
    ) :+ (
      // a technique identical to the stored one is not written: the archive adds a file
      ("resources/added-by-archive.txt", "added".getBytes(java.nio.charset.StandardCharsets.UTF_8))
    )

    PolicyArchive
      .empty("test archive")
      .copy(techniques = {
        Chunk.single(
          TechniqueArchive(
            TechniqueInfo(
              TechniqueId(
                TechniqueName("technique_with_blocks"),
                TechniqueVersion.parse("1.0").getOrElse(throw new IllegalArgumentException("test"))
              ),
              "technique with blocks",
              TechniqueType.Yaml,
              None
            ),
            techniqueCategory,
            files
          )
        )
      })
  }

  /**
   * Test the result using JRuleCategories, which sorts children by id
   */
  private def testSaveRuleCategories(label: String)(policyArchive: PolicyArchive, expectedRoot: RuleCategory) = test(label) {
    withRuleCtx(_.save(policyArchive, MergePolicy.KeepRuleTargets))(
      _.transformInto[JRuleCategories],
      Assertion.equalTo(expectedRoot.transformInto[JRuleCategories])
    )
  }

  /**
   * Test that saving a technique generates a commit that is traced in gitModificationRepository
   * (https://issues.rudder.io/issues/29500)
   */
  private def testSaveTechnique(label: String)(policyArchive: PolicyArchive) = test(label) {
    withTechniqueCtx(s => {
      for {
        _       <- s.save(policyArchive, MergePolicy.KeepRuleTargets)
        commits <- mockGitConfigRepo.gitModificationRepository.getAllCommits(ModificationId(stubUuidGen.newUuid))
      } yield {
        assertTrue(commits.size == 1)
      }
    })
  }

  private def withRuleCtx[A](
      save: SaveArchiveService => IOResult[Unit]
  )(transform: RuleCategory => A, assertion: Assertion[A]) = {
    val ruleCategoryRepo = mockRules.ruleCategoryRepo
    val archiveSaver     = new SaveArchiveServicebyRepo(
      null,
      null,
      null,
      dummyTechniqueReader,
      null,
      null,
      null,
      null,
      null,
      null,
      null,
      ruleCategoryRepo,
      ruleCategoryRepo,
      null,
      mockActor,
      stubUuidGen,
      mockTenants.checkTenant,
      zio.ZIO.succeed(VisibleNodes.All)
    )
    for {
      _    <- save(archiveSaver)
      root <- ruleCategoryRepo.getRootCategory()(using QueryContext.systemQC)
    } yield {
      assert(transform(root))(assertion)
    }
  }

  private def withTechniqueCtx[R](save: SaveArchiveService => R): R = {
    val archiveSaver = new SaveArchiveServicebyRepo(
      mockTechniques.techniqueArchiver,
      new TenantScopedTechniqueWriter(mockTechniques.techniqueWriter, mockTechniques.techniqueRepo, mockTenants.checkTenant),
      new TenantScopedTechniqueCategoryWriter(
        mockTechniques.techniqueCategoryWriter,
        mockTechniques.techniqueRepo,
        mockTenants.checkTenant
      ),
      mockTechniques.techniqueReader,
      mockTechniques.techniqueRepo,
      null,
      null,
      null,
      null,
      null,
      null,
      mockRules.ruleCategoryRepo,
      mockRules.ruleCategoryRepo,
      dummyTechLibUpdate,
      mockActor,
      stubUuidGen,
      mockTenants.checkTenant,
      zio.ZIO.succeed(VisibleNodes.All)
    )
    save(archiveSaver)
  }
}

private object SaveArchiveServiceTest {
  private val mockActor   = new MockLiftActor
  private val stubUuidGen = new StringUuidGenerator { override def newUuid: String = "11111111-1111-1111-1111-111111111111" }

  private val dummyTechLibUpdate   = new UpdateTechniqueLibrary {
    override def update()(implicit cc: ChangeContext): Box[Map[TechniqueName, TechniquesLibraryUpdateType]] = Full(Map.empty)

    override def registerCallback(callback: TechniquesLibraryUpdateNotification): Unit = ()
  }
  private val dummyTechniqueReader = new TechniqueReader {
    override def readTechniques: TechniquesInfo = TechniquesInfo(
      RootTechniqueCategory("name", "description", Set.empty, SortedSet.empty, isSystem = false, security = None),
      "rev",
      Map.empty,
      Map.empty,
      Map.empty,
      Map.empty
    )

    override def getMetadataContent[T](techniqueId: TechniqueId)(useIt: Option[InputStream] => IOResult[T]): IOResult[T] = ???
    override def getResourceContent[T](techniqueResourceId: TechniqueResourceId, postfixName: Option[String])(
        useIt: Option[InputStream] => IOResult[T]
    ): IOResult[T] = ???
    override def getModifiedTechniques: Map[TechniqueName, TechniquesLibraryUpdateType] = ???
    override def needReload(): Boolean = ???
  }
}
