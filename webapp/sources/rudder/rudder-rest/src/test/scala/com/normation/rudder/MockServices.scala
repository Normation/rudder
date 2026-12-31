/*
 *************************************************************************************
 * Copyright 2020 Normation SAS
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

package com.normation.rudder

import better.files.File
import better.files.Resource
import com.normation.appconfig.ConfigRepository
import com.normation.appconfig.GenericConfigService
import com.normation.appconfig.ModifyGlobalPropertyInfo
import com.normation.cfclerk.domain.TechniqueVersionHelper
import com.normation.errors.*
import com.normation.eventlog.EventActor
import com.normation.eventlog.ModificationId
import com.normation.inventory.domain.FullInventory
import com.normation.inventory.domain.InventoryStatus
import com.normation.inventory.domain.NodeId
import com.normation.inventory.domain.Software
import com.normation.rudder.api.*
import com.normation.rudder.api.ApiAccountKind.PublicApi
import com.normation.rudder.batch.AsyncWorkflowInfo
import com.normation.rudder.domain.Constants
import com.normation.rudder.domain.appconfig.RudderWebProperty
import com.normation.rudder.domain.archives.RuleArchiveId
import com.normation.rudder.domain.eventlog
import com.normation.rudder.domain.nodes.NodeGroup
import com.normation.rudder.domain.nodes.NodeGroupCategory
import com.normation.rudder.domain.nodes.NodeGroupCategoryId
import com.normation.rudder.domain.nodes.NodeGroupId
import com.normation.rudder.domain.nodes.NodeGroupUid
import com.normation.rudder.domain.nodes.NodeKind
import com.normation.rudder.domain.nodes.NodeState
import com.normation.rudder.domain.policies.*
import com.normation.rudder.domain.reports.*
import com.normation.rudder.domain.reports.NodeStatusReport.*
import com.normation.rudder.facts.nodes.*
import com.normation.rudder.ports.InventoryFileWatcherPort
import com.normation.rudder.reports.AgentRunInterval
import com.normation.rudder.reports.ComplianceModeName.FullCompliance
import com.normation.rudder.reports.GlobalComplianceMode
import com.normation.rudder.repository.CategoryAndNodeGroup
import com.normation.rudder.repository.FullNodeGroupCategory
import com.normation.rudder.repository.RoNodeGroupRepository
import com.normation.rudder.repository.RoRuleRepository
import com.normation.rudder.repository.WoRuleRepository
import com.normation.rudder.rest.ExtensibleAuthorizationApiMapping
import com.normation.rudder.rest.ProviderRoleExtension
import com.normation.rudder.rest.RoleApiMapping
import com.normation.rudder.rest.data.ApiAccountMapping
import com.normation.rudder.rest.data.ClearTextSecret
import com.normation.rudder.rest.lift.ApiAccountApiService
import com.normation.rudder.rest.lift.ApiAccountApiServiceV1
import com.normation.rudder.rest.lift.ComplianceAPIService
import com.normation.rudder.rule.category.RuleCategoryId
import com.normation.rudder.services.policies.NodeConfigData
import com.normation.rudder.services.policies.PolicyId
import com.normation.rudder.services.reports.ComputeCompliance
import com.normation.rudder.services.reports.NodeStatusReportInternal
import com.normation.rudder.services.reports.ReportingService
import com.normation.rudder.services.servers.AllowedNetwork
import com.normation.rudder.services.servers.PolicyServer
import com.normation.rudder.services.servers.PolicyServerManagementService
import com.normation.rudder.services.servers.PolicyServers
import com.normation.rudder.services.servers.PolicyServersUpdateCommand
import com.normation.rudder.services.workflows.WorkflowLevelService
import com.normation.rudder.tenants.*
import com.normation.rudder.users.*
import com.normation.utils.StringUuidGenerator
import com.normation.zio.UnsafeRun
import com.typesafe.config.ConfigFactory
import io.scalaland.chimney.syntax.*
import java.io.InputStream
import java.nio.charset.StandardCharsets
import java.time.Instant
import java.time.OffsetDateTime
import org.apache.commons.io.IOUtils
import org.joda.time.DateTime
import scala.collection.MapView
import scala.collection.immutable.SortedMap
import zio.*
import zio.json.ast.Json
import zio.syntax.*

/*
 * Mock services for test, especially repositories, and provides
 * test data (nodes, directives, etc)
 */

class MockSettings(wfservice: WorkflowLevelService, asyncWF: AsyncWorkflowInfo) {

  val defaultPolicyServer: PolicyServers = PolicyServers(
    PolicyServer(Constants.ROOT_POLICY_SERVER_ID, AllowedNetwork("192.168.2.0/32", "root") :: Nil),
    Nil
  )

  object policyServerManagementService extends PolicyServerManagementService {
    val repo: Ref[PolicyServers] = Ref.make(defaultPolicyServer).runNow

    override def getPolicyServers(): IOResult[PolicyServers] = repo.get

    override def savePolicyServers(policyServers: PolicyServers): IOResult[PolicyServers] = ???

    override def updatePolicyServers(
        commands: List[PolicyServersUpdateCommand],
        modId:    ModificationId,
        actor:    EventActor
    ): IOResult[PolicyServers] = {
      for {
        servers <- repo.get
        updated <- PolicyServerManagementService.applyCommands(servers, commands)
        saved   <- repo.set(updated)
      } yield updated
    }

    override def deleteRelaySystemObjects(policyServerId: NodeId): IOResult[Unit] = {
      updatePolicyServers(
        PolicyServersUpdateCommand.Delete(policyServerId) :: Nil,
        ModificationId(s"clean-${policyServerId.value}"),
        eventlog.RudderEventActor
      ).unit
    }
  }

  // a mock service that keep information in memory only
  val configService: GenericConfigService = {

    object configRepo extends ConfigRepository {
      val configs = Ref.make(Map[String, RudderWebProperty]()).runNow
      override def getConfigParameters(): IOResult[Seq[RudderWebProperty]] = {
        configs.get.map(_.values.toList)
      }
      override def saveConfigParameter(
          parameter:                RudderWebProperty,
          modifyGlobalPropertyInfo: Option[ModifyGlobalPropertyInfo]
      ): IOResult[RudderWebProperty] = {
        configs.update(_.updated(parameter.name.value, parameter)).map(_ => parameter)
      }
    }

    new GenericConfigService(ConfigFactory.empty(), configRepo, asyncWF, wfservice)
  }

}

class MockCompliance(mockDirectives: MockDirectives) {

  private val directives = mockDirectives.directives

  private def nodeGroupsRepo(nodeGroups: List[NodeGroup]) = new RoNodeGroupRepository {
    val nodesByGroup = nodeGroups
      .map(g => (g.id, Chunk.fromIterable(g.serverList)))
      .toMap

    // some targets for testing compliance queries on non-group targets (just included all special)
    val systemRuleTargets: List[FullRuleTargetInfo] = {
      List(
        PolicyServerTarget(Constants.ROOT_POLICY_SERVER_ID),
        AllTargetExceptPolicyServers,
        AllPolicyServers,
        AllTarget
      ).map(t => FullRuleTargetInfo(FullOtherTarget(t), t.target, "", isEnabled = true, isSystem = true, security = None))
    }

    override def getAll()(using qc: QueryContext): IOResult[Seq[NodeGroup]] = nodeGroups.succeed

    override def getAllNodeIdsChunk()(using qc: QueryContext): IOResult[Map[NodeGroupId, Chunk[NodeId]]] = {
      nodesByGroup.succeed
    }

    override def getNodeGroupOpt(
        id: NodeGroupId
    )(implicit qc: QueryContext): IOResult[Option[(NodeGroup, NodeGroupCategoryId)]] = {
      nodeGroups.find(_.id == id).map((_, NodeGroupCategoryId("cat1"))).succeed
    }

    override def getFullGroupLibrary()(implicit qc: QueryContext): IOResult[FullNodeGroupCategory] = {
      FullNodeGroupCategory(
        Constants.ROOT_GROUP_CATEGORY,
        name = "GroupRoot",
        description = "root of group categories",
        subCategories = Nil,
        targetInfos = systemRuleTargets ++ nodeGroups.map(g => {
          FullRuleTargetInfo(FullGroupTarget(GroupTarget(g.id), g), g.name, g.description, g.isEnabled, g.isSystem, g.security)
        }),
        isSystem = true,
        security = SecurityTag.LIBRARY_SECURITY_TAG // root must be opn
      ).succeed
    }

    def getAllByIds(ids: Seq[NodeGroupId])(using qc: QueryContext): IOResult[Seq[NodeGroup]] =
      nodeGroups.filter(x => ids.contains(x.id)).succeed

    def getGroupCategory(id: NodeGroupCategoryId)(using qc: QueryContext): IOResult[NodeGroupCategory] =
      getFullGroupLibrary()(using QueryContext.testQC).map(_.toNodeGroupCategory)

    def categoryExists(id:                   NodeGroupCategoryId)(using qc: QueryContext): IOResult[Boolean]                = ???
    def getNodeGroupCategory(id:             NodeGroupId)(using qc:         QueryContext): IOResult[NodeGroupCategory]      = ???
    def getAllNodeIds()(using qc:            QueryContext): IOResult[Map[NodeGroupId, Set[NodeId]]] = ???
    def getGroupsByCategory(includeSystem: Boolean)(implicit
        qc: QueryContext
    ): IOResult[SortedMap[List[NodeGroupCategoryId], CategoryAndNodeGroup]] = ???
    def findGroupWithAnyMember(nodeIds:      Seq[NodeId])(using qc:         QueryContext): IOResult[Seq[NodeGroupId]]       = ???
    def findGroupWithAllMember(nodeIds:      Seq[NodeId])(using qc:         QueryContext): IOResult[Seq[NodeGroupId]]       = ???
    def getRootCategory()(using qc:          QueryContext): NodeGroupCategory = ???
    def getRootCategoryPure()(using qc:      QueryContext): IOResult[NodeGroupCategory] = ???
    def getCategoryHierarchy(using qc:       QueryContext): IOResult[SortedMap[List[NodeGroupCategoryId], NodeGroupCategory]] = ???
    def getAllGroupCategories(includeSystem: Boolean)(using qc:             QueryContext): IOResult[Seq[NodeGroupCategory]] = ???
    def getParentGroupCategory(id:           NodeGroupCategoryId)(using qc: QueryContext): IOResult[NodeGroupCategory]      = ???
    def getParents_NodeGroupCategory(id: NodeGroupCategoryId)(using qc: QueryContext): IOResult[List[NodeGroupCategory]] =
      ???
    def getAllNonSystemCategories()(using qc: QueryContext): IOResult[Seq[NodeGroupCategory]] = ???
  }

  object nodeFactRepo extends NodeFactRepository {
    override def getAll()(implicit qc: QueryContext, status: SelectNodeStatus): IOResult[MapView[NodeId, CoreNodeFact]] = {
      val _                                           = (qc, status) // ignore "unused" warning
      def build(id: String, mode: Option[PolicyMode]) = {
        val nodeFact = NodeConfigData.fact1
        nodeFact.copy(id = NodeId(id), rudderSettings = nodeFact.rudderSettings.copy(policyMode = mode))
      }
      Seq(
        build("n1", Some(PolicyMode.Enforce)),
        build("n2", Some(PolicyMode.Enforce)),
        build("n3", Some(PolicyMode.Enforce)),
        build("bn1", Some(PolicyMode.Audit)),
        build("bn2", Some(PolicyMode.Audit)),
        build("bn3", Some(PolicyMode.Enforce)),
        build("bn4", Some(PolicyMode.Enforce)),
        build("bn5", Some(PolicyMode.Enforce))
      ).map(n => (n.id, n)).toMap.view.succeed
    }

    override def getNumberOfManagedNodes()(using qc: QueryContext): IOResult[RuntimeFlags] = 8.succeed
    def registerChangeCallbackAction(callback:       NodeFactChangeEventCallback): IOResult[Unit] = ???
    def getStatus(id:                                NodeId)(implicit qc:   QueryContext): IOResult[Option[InventoryStatus]] = ???
    def get(nodeId:                                  NodeId)(implicit qc:   QueryContext, status:    SelectNodeStatus): IOResult[Option[CoreNodeFact]]  = ???
    def slowGet(
        nodeId: NodeId
    )(implicit qc: QueryContext, status: SelectNodeStatus, attrs: SelectFacts): IOResult[Option[NodeFact]] = ???
    def getNodesBySoftwareName(softName:             String)(using qc:      QueryContext): IOResult[List[(NodeId, Software)]] = ???
    def slowGetAll()(implicit qc:                    QueryContext, status:  SelectNodeStatus, attrs: SelectFacts):      IOStream[NodeFact]              = ???
    def save(nodeFact:                               NodeFact)(implicit cc: ChangeContext, attrs:    SelectFacts):      IOResult[NodeFactChangeEventCC] = ???
    def setSecurityTag(nodeId: NodeId, tag: Option[SecurityTag])(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] =
      ???
    def updateInventory(inventory: FullInventory, software: Option[Iterable[Software]])(implicit
        cc: ChangeContext
    ): IOResult[NodeFactChangeEventCC] = ???
    def changeStatus(nodeId: NodeId, into: InventoryStatus)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] = ???
    def changeKind(nodeId: NodeId, kind: NodeKind)(andThen: CoreNodeFact => IOResult[Unit])(implicit
        cc: ChangeContext
    ): IOResult[NodeFactChangeEventCC] = ???
    def delete(nodeId: NodeId)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] = ???
    override def setNodeState(nodeId: NodeId, state: NodeState)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] = ???
  }

  // We want to ignore rules that are defined in `MockRules` because they may target all nodes and pollute our compliance tests
  private def rulesRepo(rules: List[Rule]) = new RoRuleRepository with WoRuleRepository {
    override def getOpt(ruleId: RuleId)(using qc: QueryContext):         IOResult[Option[Rule]] = {
      rules.find(_.id == ruleId).succeed
    }
    override def getAll(includeSystem: Boolean)(using qc: QueryContext): IOResult[Seq[Rule]]    = {
      rules.succeed
    }

    override def getIds(includeSystem:            Boolean)(using qc: QueryContext):  IOResult[Set[RuleId]]            = ???
    override def create(rule:                     Rule)(using cc:    ChangeContext): IOResult[AddRuleDiff]            = ???
    override def update(rule:                     Rule)(using cc:    ChangeContext): IOResult[Option[ModifyRuleDiff]] = ???
    override def restore(rule:                    Rule)(using cc:    ChangeContext): IOResult[Option[ModifyRuleDiff]] = ???
    override def load(rule:                       Rule)(using cc:    ChangeContext): IOResult[Unit]                   = ???
    override def unload(ruleId:                   RuleId)(using cc:  ChangeContext): IOResult[Unit]                   = ???
    override def updateSystem(rule:               Rule)(using cc:    ChangeContext): IOResult[Option[ModifyRuleDiff]] = ???
    override def delete(id:                       RuleId)(using cc:  ChangeContext): IOResult[DeleteRuleDiff]         = ???
    override def deleteSystemRule(id:             RuleId)(using cc:  ChangeContext): IOResult[DeleteRuleDiff]         = ???
    override def swapRules(newRules:              Seq[Rule]): IOResult[RuleArchiveId] = ???
    override def deleteSavedRuleArchiveId(saveId: RuleArchiveId): IOResult[Unit] = ???
  }

  /*
   * Node status reports that a test can add to the ones given to `reportingService`, so that a test can
   * seed compliance for the nodes of an already built service (ex: the node details API of `RestTestSetUp`).
   * Empty by default: seed it with `MockCompliance.nodeStatusReport` (see NodeDetailsTableComplianceTest).
   */
  val extraStatusReports: Ref[Map[NodeId, NodeStatusReport]] = Ref.make(Map.empty[NodeId, NodeStatusReport]).runNow

  def reportingService(statusReports: Map[NodeId, NodeStatusReport]): ReportingService = new ReportingService {
    def findRuleNodeStatusReports(nodeIds: Set[NodeId], filterByRules: Set[RuleId])(implicit
        qc: QueryContext
    ): IOResult[Map[NodeId, NodeStatusReport]] = {
      val filteredNodeReports = statusReports.view.filterKeys(nodeIds.contains(_)).toMap
      ReportingService.filterReportsByRules(filteredNodeReports, filterByRules).succeed
    }
    // used in node details API. Same logic as the real implementation, see `ReportingServiceImpl`
    def getSystemAndUserCompliance(
        optNodeIds: Option[Set[NodeId]]
    )(implicit
        qc:         QueryContext
    ): IOResult[SystemUserComplianceRun] = {
      extraStatusReports.get.map { extra =>
        val all = statusReports ++ extra
        SystemUserComplianceRun.fromNodeStatusReports(optNodeIds match {
          case Some(nodeIds) => all.view.filterKeys(nodeIds.contains(_)).toMap
          case None          => all
        })
      }
    }

    def findDirectiveNodeStatusReports(
        nodeIds:            Set[NodeId],
        filterByDirectives: Set[DirectiveId]
    )(implicit qc: QueryContext): IOResult[Map[NodeId, NodeStatusReport]] = {
      val filteredNodeReports = statusReports.view.filterKeys(nodeIds.contains(_)).toMap
      ReportingService.filterReportsByDirectives(filteredNodeReports, filterByDirectives).succeed
    }

    def getGlobalUserCompliance()(implicit qc: QueryContext): IOResult[Option[(ComplianceLevel, Long)]] = {
      val compliance = ComplianceLevel(14, 25, 24, 0, 3, 5, 15, 5, 54, 13, 6, 7, 32, 1)
      Some((compliance, compliance.complianceWithoutPending().toLong)).succeed
    }

    // same logic as the real implementation, see `ReportingServiceImpl`
    def findDirectiveRuleStatusReportsByRule(
        ruleId: RuleId
    )(implicit qc: QueryContext): IOResult[Map[NodeId, NodeStatusReport]] = {
      ReportingService.filterReportsByRules(statusReports, Set(ruleId)).succeed
    }
    def findNodeStatusReport(nodeId:            NodeId)(implicit qc: QueryContext): IOResult[NodeStatusReport] = ???
    def findUserNodeStatusReport(nodeId:        NodeId)(implicit qc: QueryContext): IOResult[NodeStatusReport] = ???
    def findSystemNodeStatusReport(nodeId:      NodeId)(implicit qc: QueryContext): IOResult[NodeStatusReport] = ???
    def getUserNodeStatusReports()(implicit qc: QueryContext): IOResult[Map[NodeId, NodeStatusReport]] = ???
    def findStatusReportsForDirective(directiveId: DirectiveId)(implicit
        qc: QueryContext
    ): IOResult[Map[NodeId, NodeStatusReport]] = ???
  }

  val complianceAPIService: ComplianceAPIService = {
    import simpleExample.*
    import complexExample.*
    buildComplianceService(
      simpleCustomRules ++ complexCustomRules,
      simpleCustomNodeGroups ++ complexCustomNodeGroups,
      simpleStatusReports ++ complexStatusReports
    )
  }

  object simpleExample {

    /*
    Nodes N1 and N2,

    Groups G1 (containing N1 and N2) and G2 (containing N2) and G3 containing N1

    Rules R1 (applying to G1), R2 (applying to G1 but excluding G2), and R3 (applying to G2 and G3)
     */

    val simpleStatusReports: Map[NodeId, NodeStatusReport] = Map(
      // R1, R2, R3 apply on N1
      nodeId(1) -> simpleNodeStatusReport(
        nodeId(1),
        Set(
          simpleRuleNodeStatusReport(nodeId(1), ruleId(1), directives.techniqueWithBlocksDirective.id, ReportType.EnforceSuccess),
          simpleRuleNodeStatusReport(nodeId(1), ruleId(2), directives.fileTemplateVariables2.id, ReportType.EnforceRepaired),
          simpleRuleNodeStatusReport(nodeId(1), ruleId(3), directives.rpmDirective.id, ReportType.EnforceError)
        )
      ),
      // R1, R3 apply on N2
      nodeId(2) -> simpleNodeStatusReport(
        nodeId(2),
        Set(
          simpleRuleNodeStatusReport(nodeId(2), ruleId(1), directives.techniqueWithBlocksDirective.id, ReportType.EnforceSuccess),
          simpleRuleNodeStatusReport(nodeId(2), ruleId(3), directives.rpmDirective.id, ReportType.EnforceError)
        )
      )
    )

    val g1: NodeGroup = NodeGroup(
      nodeGroupId(1),
      name = "G1",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = (1 to 2).map(nodeId).toSet,
      _isEnabled = true,
      security = None
    )

    val g2: NodeGroup = NodeGroup(
      nodeGroupId(2),
      name = "G2",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(2)),
      _isEnabled = true,
      security = None
    )

    val g3: NodeGroup = NodeGroup(
      nodeGroupId(3),
      name = "G3",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(1)),
      _isEnabled = true,
      security = None
    )

    val r1: Rule = Rule(
      ruleId(1),
      "R1",
      RuleCategoryId("rulecat1"),
      Set(GroupTarget(g1.id)),
      Set(directives.techniqueWithBlocksDirective.id),
      security = None
    )

    val r2: Rule = Rule(
      ruleId(2),
      "R2",
      RuleCategoryId("rulecat1"),
      Set(
        TargetExclusion(TargetIntersection(Set(GroupTarget(g1.id))), TargetIntersection(Set(GroupTarget(g2.id))))
      ), // include G1 but not G2, ie only node1
      Set(directives.fileTemplateVariables2.id),
      security = None
    )

    val r3: Rule = Rule(
      ruleId(3),
      "R3",
      RuleCategoryId("rulecat1"),
      Set(GroupTarget(g1.id), GroupTarget(g3.id)),
      Set(directives.rpmDirective.id),
      security = None
    )

    val simpleCustomRules: List[Rule] = List(r1, r2, r3)

    val simpleCustomNodeGroups: List[NodeGroup] = List(g1, g2, g3)

    private def nodeId(id:      Int): NodeId      = NodeId("n" + id)
    private def ruleId(id:      Int): RuleId      = RuleId(RuleUid("r" + id))
    private def nodeGroupId(id: Int): NodeGroupId = NodeGroupId(NodeGroupUid("g" + id))
  }

  object complexExample {

    /*
    Nodes N1, N2, N3, N4, N5

    Groups G1 (with N1, N2), G2 (N2), G3 (N1), G4 (N3, N4, N5), G5 (N2, N3), G6(N4, N5)

    Directives D1, D2, D3, D4, D5, D6

    Rules

    - R1, which applies D1 to G1
    - R2, which applies D2 to G1 but not G2
    - R3, which applies D3 to G2 and G3
    - R4, which applies D4 to G4 and G5
    - R5, which applies D5 to G6 but not G4 (so nothing)
    - R6, which applies D4,D6 to G6 (so we will have skipped on D4)
     */

    val g1: NodeGroup = NodeGroup(
      nodeGroupId(1),
      name = "G1",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(1), nodeId(2)),
      _isEnabled = true,
      security = None
    )
    val g2: NodeGroup = NodeGroup(
      nodeGroupId(2),
      name = "G2",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(2)),
      _isEnabled = true,
      security = None
    )
    val g3: NodeGroup = NodeGroup(
      nodeGroupId(3),
      name = "G3",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(1)),
      _isEnabled = true,
      security = None
    )
    val g4: NodeGroup = NodeGroup(
      nodeGroupId(4),
      name = "G4",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(3), nodeId(4), nodeId(5)),
      _isEnabled = true,
      security = None
    )
    val g5: NodeGroup = NodeGroup(
      nodeGroupId(5),
      name = "G5",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(2), nodeId(3)),
      _isEnabled = true,
      security = None
    )
    val g6: NodeGroup = NodeGroup(
      nodeGroupId(6),
      name = "G6",
      description = "",
      properties = Nil,
      query = None,
      isDynamic = false,
      serverList = Set(nodeId(4), nodeId(5)),
      _isEnabled = true,
      security = None
    )

    val d1 = directives.fileTemplateDirecive1
    val d2 = directives.fileTemplateVariables2
    val d3 = directives.rpmDirective
    val d4 = directives.fileTemplateDirecive1
    val d5 = directives.fileTemplateVariables2
    val d6 = directives.copyGitFileDirective

    val r1: Rule = Rule(
      ruleId(1),
      "R1",
      RuleCategoryId("rulecat1"),
      Set(GroupTarget(g1.id)),
      Set(d1.id),
      security = None
    )

    val r2: Rule = Rule(
      ruleId(2),
      "R2",
      RuleCategoryId("rulecat1"),
      Set(
        TargetExclusion(TargetIntersection(Set(GroupTarget(g1.id))), TargetIntersection(Set(GroupTarget(g2.id))))
      ), // include G1 but not G2
      Set(d2.id),
      security = None
    )

    val r3: Rule = Rule(
      ruleId(3),
      "R3",
      RuleCategoryId("rulecat1"),
      Set(GroupTarget(g2.id), GroupTarget(g3.id)),
      Set(d3.id),
      security = None
    )

    val r4: Rule = Rule(
      ruleId(4),
      "R4",
      RuleCategoryId("rulecat1"),
      Set(GroupTarget(g4.id), GroupTarget(g5.id)),
      Set(d4.id),
      security = None
    )

    val r5: Rule = Rule(
      ruleId(5),
      "R5",
      RuleCategoryId("rulecat1"),
      Set(
        TargetExclusion(TargetIntersection(Set(GroupTarget(g6.id))), TargetIntersection(Set(GroupTarget(g4.id))))
      ), // include G6 but not G4 (no node at all)
      Set(d5.id),
      security = None
    )

    val r6: Rule = Rule(
      ruleId(6),
      "R6",
      RuleCategoryId("rulecat1"),
      Set(GroupTarget(g6.id)),
      Set(d4.id, d6.id),
      security = None
    )

    val complexStatusReports: Map[NodeId, NodeStatusReport] = Map(
      // R1, R2, R3 apply on N1
      nodeId(1) -> simpleNodeStatusReport(
        nodeId(1),
        Set(
          simpleRuleNodeStatusReport(nodeId(1), ruleId(1), d1.id, ReportType.EnforceSuccess),
          simpleRuleNodeStatusReport(nodeId(1), ruleId(2), d2.id, ReportType.EnforceRepaired),
          simpleRuleNodeStatusReport(nodeId(1), ruleId(3), d3.id, ReportType.EnforceError)
        )
      ),
      // R1, R3, R4 apply on N2
      nodeId(2) -> simpleNodeStatusReport(
        nodeId(2),
        Set(
          simpleRuleNodeStatusReport(nodeId(2), ruleId(1), d1.id, ReportType.EnforceSuccess),
          simpleRuleNodeStatusReport(nodeId(2), ruleId(3), d3.id, ReportType.EnforceError),
          simpleRuleNodeStatusReport(nodeId(2), ruleId(4), d4.id, ReportType.EnforceSuccess)
        )
      ),
      // R4 applies on N3
      nodeId(3) -> simpleNodeStatusReport(
        nodeId(3),
        Set(
          simpleRuleNodeStatusReport(nodeId(3), ruleId(4), d4.id, ReportType.EnforceSuccess)
        )
      ),
      // R4 applies D4 on N4
      // R6 applies D6 on N4
      nodeId(4) -> simpleNodeStatusReport(
        nodeId(4),
        Set(
          simpleRuleNodeStatusReport(nodeId(4), ruleId(4), d4.id, ReportType.EnforceSuccess),
          simpleRuleNodeStatusReport(nodeId(4), ruleId(6), d6.id, ReportType.EnforceSuccess)
        ),
        List(
          OverriddenPolicy(
            PolicyId(ruleId(6), d4.id, TechniqueVersionHelper("1.0")),
            PolicyId(ruleId(4), d4.id, TechniqueVersionHelper("1.0"))
          ),
          OverriddenPolicy(
            PolicyId(ruleId(6), d4.id, TechniqueVersionHelper("1.0")),
            PolicyId(ruleId(5), d4.id, TechniqueVersionHelper("1.0"))
          )
        )
      ),
      // R4 applies D4 on N5
      // R6 applies D6 on N5
      nodeId(5) -> simpleNodeStatusReport(
        nodeId(5),
        Set(
          simpleRuleNodeStatusReport(nodeId(5), ruleId(4), d4.id, ReportType.EnforceSuccess),
          simpleRuleNodeStatusReport(nodeId(5), ruleId(6), d6.id, ReportType.EnforceSuccess)
        ),
        List(
          OverriddenPolicy(
            PolicyId(ruleId(6), d4.id, TechniqueVersionHelper("1.0")),
            PolicyId(ruleId(4), d4.id, TechniqueVersionHelper("1.0"))
          ),
          OverriddenPolicy(
            PolicyId(ruleId(6), d4.id, TechniqueVersionHelper("1.0")),
            PolicyId(ruleId(5), d4.id, TechniqueVersionHelper("1.0"))
          )
        )
      ),
      // R5 targets nothing at all because no node is targeted
      // R6 is skipped, there are some reports with 'overrides'
      nodeId(6) -> simpleNodeStatusReport(
        nodeId(6),
        Set(
          simpleRuleNodeStatusReport(nodeId(6), ruleId(4), d4.id, ReportType.NoAnswer),
          simpleRuleNodeStatusReport(nodeId(6), ruleId(5), d4.id, ReportType.NoAnswer)
        ),
        List(
          OverriddenPolicy(
            PolicyId(ruleId(6), d4.id, TechniqueVersionHelper("1.0")),
            PolicyId(ruleId(4), d4.id, TechniqueVersionHelper("1.0"))
          ),
          OverriddenPolicy(
            PolicyId(ruleId(6), d4.id, TechniqueVersionHelper("1.0")),
            PolicyId(ruleId(5), d4.id, TechniqueVersionHelper("1.0"))
          )
        )
      )
    )

    val complexCustomRules: List[Rule] = List(r1, r2, r3, r4, r5, r6)

    val complexCustomNodeGroups: List[NodeGroup] = List(g1, g2, g3, g4, g5, g6)

    // prefix all ids with "b" to avoid id collision with simpleExample
    private def nodeId(id:      Int): NodeId      = NodeId("bn" + id)
    private def ruleId(id:      Int): RuleId      = RuleId(RuleUid("br" + id))
    private def nodeGroupId(id: Int): NodeGroupId = NodeGroupId(NodeGroupUid("bg" + id))
  }

  private def buildComplianceService(
      customRules:      List[Rule],
      customNodeGroups: List[NodeGroup],
      statusesReports:  Map[NodeId, NodeStatusReport]
  ): ComplianceAPIService = {
    new ComplianceAPIService(
      rulesRepo(customRules),
      nodeFactRepo,
      nodeGroupsRepo(customNodeGroups),
      reportingService(statusesReports),
      mockDirectives.directiveRepo,
      GlobalComplianceMode(FullCompliance).succeed,
      GlobalPolicyMode(PolicyMode.Enforce, PolicyModeOverrides.Always).succeed
    )
  }

  private def simpleRuleNodeStatusReport(
      nodeId:      NodeId,
      ruleId:      RuleId,
      directiveId: DirectiveId,
      reportType:  ReportType,
      policyType:  PolicyTypeName = PolicyTypeName.rudderBase
  ): RuleNodeStatusReport = {
    RuleNodeStatusReport(
      nodeId,
      ruleId,
      policyType,
      None,
      None,
      Map(
        directiveId -> DirectiveStatusReport(
          directiveId,
          PolicyTypes(NonEmptyChunk(policyType)),
          None,
          List(
            ValueStatusReport(
              s"${directiveId.serialize}-component-${ruleId.serialize}-${nodeId.value}",
              s"${directiveId.serialize}-component-${ruleId.serialize}-${nodeId.value}",
              List(
                ComponentValueStatusReport(
                  s"${directiveId.serialize}-component-value-${ruleId.serialize}-${nodeId.value}",
                  s"${directiveId.serialize}-component-value-${ruleId.serialize}-${nodeId.value}",
                  s"report-${ruleId.serialize}-${nodeId.value}",
                  List(MessageStatusReport(reportType, None))
                )
              )
            )
          ),
          agentRunTime = None,
          occurrence = None
        )
      ),
      DateTime.parse("2100-01-01T00:00:00.000Z")
    )
  }

  /*
   * Build the status report of a node, with one rule report per given (policy type, report type) - each
   * one on its own rule, so that they don't get merged. Compliance is then, for each policy type, the
   * ratio of report types given for it.
   * Meant to seed `extraStatusReports` in tests which need node compliance (user and/or system).
   */
  def nodeStatusReport(nodeId: NodeId, reports: (PolicyTypeName, ReportType)*): NodeStatusReport = {
    simpleNodeStatusReport(
      nodeId,
      reports.zipWithIndex.map {
        case ((policyType, reportType), i) =>
          simpleRuleNodeStatusReport(
            nodeId,
            RuleId(RuleUid(s"rule-${nodeId.value}-${i}")),
            directives.rpmDirective.id,
            reportType,
            policyType
          )
      }.toSet
    )
  }

  private def simpleNodeStatusReport(
      nodeId:          NodeId,
      ruleNodeReports: Set[RuleNodeStatusReport],
      overrides:       List[OverriddenPolicy] = List.empty
  ): NodeStatusReport = {
    NodeStatusReportInternal
      .buildWith(
        nodeId,
        ComputeCompliance(
          DateTime.parse("2023-01-01T00:00:00.000Z"),
          NodeExpectedReports(
            nodeId,
            NodeConfigId(s"${nodeId.value}-config"),
            DateTime.parse("2023-01-01T00:00:00.000Z"),
            None,
            NodeModeConfig(
              GlobalComplianceMode(FullCompliance),
              AgentRunInterval(None, 1, 0, 0, 0),
              None,
              GlobalPolicyMode(PolicyMode.Enforce, PolicyModeOverrides.Unoverridable),
              None
            ),
            Nil,
            ScheduleSince.empty,
            List.empty,
            List.empty
          ),
          DateTime.parse("2024-01-01T00:00:00.000Z")
        ),
        RunComplianceInfo.OK,
        overrides,
        ruleNodeReports
      )
      .toNodeStatusReport()
  }

}

class MockInventoryFileWatcher extends InventoryFileWatcherPort {

  override def startWatcher(): IOResult[Unit] = ZIO.succeed(())

  override def stopWatcher(): IOResult[Unit] = ZIO.succeed(())

  override def restartWatcher(): IOResult[Unit] = ZIO.succeed(())
}

class MockUserManagement(userInfos: List[UserInfo], userSessions: List[UserSession], usersConfigFile: File) {

  object userRepo extends UserRepository {

    override def logStartSession(
        userId:            String,
        permissions:       List[String],
        authz:             List[String],
        tenants:           String,
        sessionId:         SessionId,
        authenticatorName: String,
        date:              OffsetDateTime
    ): IOResult[Unit] = ???

    override def logCloseSession(userId: String, date: OffsetDateTime, cause: String): IOResult[Unit] = ???

    override def closeAllOpenSession(endDate: OffsetDateTime, endCause: String): IOResult[Unit] = ???

    override def getLastPreviousLogin(userId: String, closedSessionsOnly: Boolean): IOResult[Option[UserSession]] = {
      userSessions.find(us => us.userId == userId && (!closedSessionsOnly || !us.isOpen)).succeed
    }

    override def deleteOldSessions(olderThan: OffsetDateTime): IOResult[Unit] = ???

    override def setExistingUsers(
        origin:          String,
        userIds:         List[String],
        trace:           EventTrace,
        isCaseSensitive: Boolean
    ): IOResult[Set[String]] = ???

    override def addUser(
        origin:          String,
        userId:          String,
        trace:           EventTrace,
        isCaseSensitive: Boolean
    ): IOResult[Boolean] = ???

    override def disable(
        userIds:           List[String],
        notLoggedSince:    Option[OffsetDateTime],
        excludeFromOrigin: List[String],
        trace:             EventTrace
    ): IOResult[List[String]] = {
      userIds.succeed
    }

    override def delete(
        userIds:           List[String],
        notLoggedSince:    Option[OffsetDateTime],
        excludeFromOrigin: List[String],
        initialStatus:     Option[UserStatus],
        trace:             EventTrace
    ): IOResult[List[String]] = {
      userIds.succeed
    }

    override def purge(
        userIds:           List[String],
        deletedSince:      Option[OffsetDateTime],
        excludeFromOrigin: List[String],
        trace:             EventTrace
    ): IOResult[List[String]] = ???

    override def setActive(userIds: List[String], trace: EventTrace): IOResult[Unit] = {
      ZIO.unit
    }

    override def updateInfo(
        userId:    String,
        name:      Option[Option[String]],
        email:     Option[Option[String]],
        otherInfo: Option[Json.Obj]
    ): IOResult[Unit] = {
      ZIO.unit
    }

    override def getAll(): IOResult[List[UserInfo]] = userInfos.succeed

    override def get(userId: String, isCaseSensitive: Boolean): IOResult[Option[UserInfo]] = {
      userInfos.find(_.id == userId).succeed
    }

    override def getAllStatuses(): IOResult[Map[String, UserStatus]] = ???
  }

  val usersInputStream: () => InputStream = () => IOUtils.toInputStream(usersConfigFile.contentAsString, StandardCharsets.UTF_8)

  val argon2Params              = Argon2EncoderParams(Argon2Memory(0), Argon2Iterations(0), Argon2Parallelism(0))
  val passwordEncoderDispatcher = new PasswordEncoderDispatcher(0, argon2Params)

  val fileUserDetailListProvider: FileUserDetailListProvider = {
    val usersFile = UserFile(usersConfigFile.pathAsString, usersInputStream)

    val roleApiMapping = new RoleApiMapping(new ExtensibleAuthorizationApiMapping(Nil))

    val res =
      new FileUserDetailListProvider(roleApiMapping, usersFile, passwordEncoderDispatcher)
    res.reload()
    res
  }

  val userManagementService: UserManagementService = {
    new UserManagementService(
      userRepo,
      fileUserDetailListProvider,
      passwordEncoderDispatcher,
      UserFile(usersConfigFile.pathAsString, usersInputStream).succeed
    )
  }

  val providerRoleExtension: Map[String, ProviderRoleExtension] = Map("file" -> ProviderRoleExtension.WithOverride)
  val authBackendProviders:  Set[String]                        = Set("file")

}

object MockUserManagement {
  // Default mock with fake values and returning the temporary directory for cleanup
  def apply(resourceFile: String = "test-users.xml"): (File, MockUserManagement) = {
    val tmpDir = File.newTemporaryDirectory("rudder-users")
    (tmpDir, new MockUserManagement(fakeUsers, fakeUserSessions, fakeUserFile(tmpDir, resourceFile)))
  }

  val fakeUsers:        List[UserInfo]    = {
    List(
      UserInfo( // user3 not in the file will get empty permissions and authz
        "user3",
        OffsetDateTime.parse("2024-02-01T01:01:01Z"),
        UserStatus.Disabled,
        "manager",
        Some("User 3"),
        Some("user3@example.com"),
        None,
        List.empty,
        Json.Obj("some" -> Json.Str("value"))
      ),
      UserInfo(
        "user2",
        OffsetDateTime.parse("2024-02-01T01:01:01Z"),
        UserStatus.Active,
        "file",
        None,
        None,
        None,
        List.empty,
        Json.Obj()
      ),
      UserInfo(
        "user1",
        OffsetDateTime.parse("2024-02-01T01:01:01Z"),
        UserStatus.Active,
        "file",
        None,
        None,
        None,
        List.empty,
        Json.Obj()
      )
    )
  }
  val fakeUserSessions: List[UserSession] = {
    List(
      UserSession(
        "user2",
        SessionId("s2-2"),
        OffsetDateTime.parse("2024-02-29T00:00:00Z"),
        "file",
        List.empty,
        List.empty,
        None,
        None,
        None
      ),
      UserSession(
        "user2",
        SessionId("s2-1"),
        OffsetDateTime.parse("2024-02-28T12:34:00Z"),
        "file",
        List.empty,
        List.empty,
        Some("a-previous-tenant-zone"),
        Some(OffsetDateTime.parse("2024-02-28T12:34:00Z")),
        None
      )
    )
  }

  // copy the resource file to a temporary directory
  def fakeUserFile(tmpDir: File, resourceFile: String) = Resource
    .asStream(resourceFile)
    .map(IOUtils.toString(_, StandardCharsets.UTF_8))
    .map(File(tmpDir, resourceFile).writeText(_))
    .getOrElse(throw new Exception(s"Cannot find ${resourceFile} in test resources"))
}

class MockApiAccountService(userService: com.normation.rudder.users.UserService) {
  // Our API accounts
  val apiAccounts: Map[ApiAccountId, ApiAccountWithToken] = {
    val accountCreationDate = Instant.parse("2025-02-12T10:55:00Z")
    val accountExpireDate   = Instant.parse("2025-08-12T00:00:00Z")
    List(
      ApiAccountWithToken(
        ApiAccountId("system-token"),
        ApiAccountKind.System, // must be filtered out
        ApiAccountName("system"),
        AccountToken(Some(ApiTokenHash.fromHashValue("v2:system-hashed-token")), accountCreationDate),
        "system",
        isEnabled = true,
        creationDate = accountCreationDate,
        lastAuthentication = AccountLastAuthentication.Unknown,
        TenantAccessGrant.All
      ),
      // a standard admin account with v1 token: as of 8.3, it is disabled in entry2ApiAccount whatever ldap content says
      ApiAccountWithToken(
        ApiAccountId("old1"),
        ApiAccountKind.PublicApi(ApiAuthorization.RW, None),
        ApiAccountName("old account"),
        AccountToken(Some(ApiTokenHash.fromHashValue("some-clear-token")), accountCreationDate),
        "old account",
        isEnabled = false,     // done when reading account
        creationDate = accountCreationDate,
        lastAuthentication = AccountLastAuthentication.Unknown,
        TenantAccessGrant.All
      ),
      // a standard admin account with rights on everything/all tenants
      ApiAccountWithToken(
        ApiAccountId("user1"),
        ApiAccountKind.PublicApi(ApiAuthorization.RW, ApiAccountExpirationPolicy.NeverExpire),
        ApiAccountName("user one"),
        AccountToken(Some(ApiTokenHash.fromHashValue("v2:some-hashed-token")), accountCreationDate),
        "number one user",
        isEnabled = true,
        creationDate = accountCreationDate,
        lastAuthentication = AccountLastAuthentication.Unknown,
        TenantAccessGrant.All
      ),
      // limited account
      ApiAccountWithToken(
        ApiAccountId("user2"),
        ApiAccountKind.PublicApi(
          ApiAuthorization.ACL(ApiAclElement(AclPath.parse("/some/endpoint/*").toOption.get, Set(HttpAction.GET)) :: Nil),
          ApiAccountExpirationPolicy.ExpireAtDate(accountExpireDate)
        ),
        ApiAccountName("user2"),
        AccountToken(Some(ApiTokenHash.fromHashValue("v2:some-hashed-token")), accountCreationDate),
        "number one user",
        isEnabled = true,
        creationDate = accountCreationDate,
        lastAuthentication = AccountLastAuthentication.AtDate(accountCreationDate.plus(1.minute)),
        TenantAccessGrant.ByTenants(Chunk(TenantAccess(TenantId("zone1"))))
      )
    ).map(a => (a.id, a)).toMap
  }

  val repository = new RoApiAccountRepository with WoApiAccountRepository {
    private val accounts = Ref.Synchronized
      .make(apiAccounts)
      .runNow

    override def getAllStandardAccounts: IOResult[Seq[ApiAccount]] = {
      accounts.get.map(_.values.toList.filter(_.kind.isInstanceOf[PublicApi]).map(_.transformInto[ApiAccount]))
    }

    override def getByToken(hashedToken: ApiTokenHash): IOResult[Option[ApiAccount]] = {
      for {
        account <- accounts.get.map(_.collectFirst { case (_, a) if a.token.authenticationHash.contains(hashedToken) => a })
      } yield {
        account.map(_.transformInto[ApiAccount])
      }
    }

    override def getById(id: ApiAccountId): IOResult[Option[ApiAccount]] = {
      for {
        account <- accounts.get.map(_.get(id))
      } yield {
        account.map(_.transformInto[ApiAccount])
      }
    }

    override def getByIdWithToken(id: ApiAccountId): IOResult[Option[ApiAccountWithToken]] = {
      accounts.get.map(_.get(id))
    }

    override def getSystemAccount: ApiAccount = {
      // don't use the account map so that if it get deleted by tests, we track that
      getById(ApiAccountId("system-token")).notOptional(s"Missing system account").runNow
    }

    override def save(principal: ApiAccountWithToken, modId: ModificationId, actor: EventActor): IOResult[ApiAccountWithToken] = {
      accounts.update(_ + ((principal.id, principal))).map(_ => principal)
    }

    override def delete(id: ApiAccountId, modId: ModificationId, actor: EventActor): IOResult[ApiAccountId] = {
      accounts.update(_.removed(id)).map(_ => id)
    }

    override def updateLastAuthenticationDate(id: ApiAccountId, date: Instant): IOResult[Unit] = {
      accounts
        .update(_.map {
          case (`id`, principal) => (id, principal.copy(lastAuthentication = AccountLastAuthentication.AtDate(date)))
          case o                 => o
        })
    }

    override def isSystemToken(apiTokenHash: ApiTokenHash): Boolean = {
      apiAccounts(ApiAccountId("system-token")).token.authenticationHash.exists(_.equalsToken(apiTokenHash))
    }
  }

  val service: ApiAccountApiService = {

    // mapping from/to rest data
    val mapper = {
      val knownIds     = Ref.make(List("144ce2af-57d6-4e92-bdc1-1fdf2d88c2b1", "e16114be-94ee-497f-8d17-7b258c8e5624")).runNow
      val knownTokens  = Ref.make(List("t1-ca5a50899d25cd3ff148350843a9d435", "t2-29d5c3cdca39bd7ba81e7e0f88084689")).runNow
      val creationDate = Instant.parse("2025-02-10T16:37:19Z")
      // we have two known IDs, then just random stuff

      val generateId     = knownIds.modify {
        case Nil    => (ApiAccountId(scala.util.Random.nextString(5)), Nil)
        case h :: t => (ApiAccountId(h), t)
      }
      // same than ids for tokens
      val generateSecret = knownTokens.modify {
        case Nil    => (ClearTextSecret(scala.util.Random.nextString(10)), Nil)
        case h :: t => (ClearTextSecret(h), t)
      }

      def generateToken(secret: ClearTextSecret): IOResult[ApiTokenHash] =
        ApiTokenHash.fromSecret(secret.transformInto[ApiTokenSecret]).succeed

      new ApiAccountMapping(creationDate.succeed, generateId, generateSecret, generateToken)
    }

    val uuidGen = new StringUuidGenerator { override def newUuid: String = "not used" }
    new ApiAccountApiServiceV1(repository, repository, mapper, uuidGen, userService)

  }
}
