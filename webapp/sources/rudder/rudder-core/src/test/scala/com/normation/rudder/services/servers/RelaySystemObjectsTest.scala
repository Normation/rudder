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

package com.normation.rudder.services.servers

import com.normation.errors.*
import com.normation.inventory.domain.AcceptedInventory
import com.normation.inventory.domain.NodeId
import com.normation.rudder.MockDirectives
import com.normation.rudder.MockGitConfigRepo
import com.normation.rudder.MockGlobalParam
import com.normation.rudder.MockNodeGroups
import com.normation.rudder.MockNodes
import com.normation.rudder.MockRules
import com.normation.rudder.MockTechniques
import com.normation.rudder.MockTenants
import com.normation.rudder.domain.nodes.NodeGroupCategoryId
import com.normation.rudder.domain.policies.ActiveTechniqueId
import com.normation.rudder.facts.nodes.MockLdapFactStorage
import com.normation.rudder.services.nodes.DeletePolicyServerPolicies
import com.normation.rudder.tenants.*
import com.normation.zio.*
import com.softwaremill.quicklens.*
import org.junit.runner.*
import org.specs2.mutable.*
import org.specs2.runner.*
import zio.*

/*
 * What Rudder creates for a relay must be deleted with it, whatever was already deleted.
 */
@RunWith(classOf[JUnitRunner])
class RelaySystemObjectsTest extends Specification {
  sequential

  implicit val cc: ChangeContext = ChangeContext.newForRudder()
  implicit val qc: QueryContext  = QueryContext.systemQC

  val relay:    NodeId               = NodeId("relay-to-delete")
  val other:    NodeId               = NodeId("other-relay")
  val networks: List[AllowedNetwork] = List(AllowedNetwork("192.168.2.0/24", "net"))

  val mockTechniques: MockTechniques = MockTechniques(new MockGitConfigRepo(""))
  val mockTenants:    MockTenants    = new MockTenants()

  // new repositories for each example, with two relays
  class Rudder {
    val directives = new MockDirectives(mockTechniques, mockTenants).directiveRepo
    val rules      = new MockRules(mockTenants).ruleRepo
    val groups     = new MockNodeGroups(new MockNodes(mockTenants), new MockGlobalParam(mockTenants), mockTenants).groupsRepo
    val ldap       = new MockLdapFactStorage()
    val service    =
      new PolicyServerManagementServiceImpl(ldap.ldap, ldap.rudderDit, null, groups, groups, directives, rules, rules)

    def createObjects(id: NodeId): IOResult[Unit] = {
      val objects = PolicyServerConfigurationObjects.getConfigurationObject(id)
      ZIO.foreachDiscard(objects.targets)(groups.createPolicyServerTarget(_)) *>
      ZIO.foreachDiscard(objects.groups)(groups.create(_, NodeGroupCategoryId("GroupRoot"))) *>
      ZIO.foreachDiscard(objects.directives) { case (t, d) => directives.saveSystemDirective(ActiveTechniqueId(t.value), d) } *>
      ZIO.foreachDiscard(objects.rules)(rules.create(_))
    }

    def add(id: NodeId, networks: List[AllowedNetwork]): IOResult[Unit] = {
      service.updatePolicyServers(PolicyServersUpdateCommand.Add(PolicyServer(id, networks)) :: Nil, cc.modId, cc.actor).unit
    }

    // everything in Rudder with the ID of that relay in its own ID
    def objectsOf(id: NodeId): List[String] = (for {
      r <- rules.getAll(includeSystem = true).map(_.map(_.id.serialize))
      d <- directives.getFullDirectiveLibrary().map(_.allDirectives.keys.map(_.serialize))
      g <- groups.getFullGroupLibrary().map(_.allTargets.keys.map(_.target))
      s <- service.getPolicyServers().map(_.relays.map(s => s"server:${s.id.value}"))
    } yield (r ++ d ++ g ++ s).toList.filter(_.contains(id.value)).sorted).runNow

    // networks are added without event log
    (createObjects(relay) *> createObjects(other) *> add(relay, Nil) *> add(other, Nil)).runNow
  }

  def expected(id: NodeId): List[String] = List(
    s"common-hasPolicyServer-${id.value}",
    s"group:hasPolicyServer-${id.value}",
    s"hasPolicyServer-${id.value}",
    s"policy-server-${id.value}",
    s"policyServer:${id.value}",
    s"rudder-service-apache-${id.value}",
    s"rudder-service-relayd-${id.value}",
    s"server-common-${id.value}",
    s"server:${id.value}"
  )

  "Deleting the system objects of a relay" should {
    "delete all of them, and only them" in {
      val rudder = new Rudder
      val before = rudder.objectsOf(relay)
      rudder.service.deleteRelaySystemObjects(relay).runNow

      (before must containTheSameElementsAs(expected(relay))) and
      (rudder.objectsOf(relay) must beEqualTo(Nil)) and
      (rudder.objectsOf(other) must containTheSameElementsAs(expected(other)))
    }

    "succeed when they are already deleted" in {
      val rudder = new Rudder
      rudder.service.deleteRelaySystemObjects(relay).runNow
      rudder.service.deleteRelaySystemObjects(relay).either.runNow must beRight
    }

    "keep what a rule uses when that rule can't be deleted, then complete the deletion when called again" in {
      val rudder = new Rudder
      val rule   = PolicyServerConfigurationObjects.rulePolicyServer(relay, PolicyServerConfigurationObjects.relayTechniques)
      val others = Set(PolicyServerConfigurationObjects.ruleCommonHasPolicyServer(relay).id.serialize, s"server:${relay.value}")
      def setSystem(isSystem: Boolean): Unit = {
        rudder.rules.rulesMap.update(_ + (rule.id -> rule.modify(_.isSystem).setTo(isSystem))).runNow
      }

      setSystem(false)
      val res    = rudder.service.deleteRelaySystemObjects(relay).either.runNow
      val remain = rudder.objectsOf(relay)
      setSystem(true)
      rudder.service.deleteRelaySystemObjects(relay).runNow

      (res.left.map(_.fullMsg) must beLeft(contain(rule.id.serialize))) and
      (remain must containTheSameElementsAs(expected(relay).filterNot(others.contains))) and
      (rudder.objectsOf(relay) must beEqualTo(Nil))
    }

    "be refused for the root server" in {
      val rudder = new Rudder
      rudder.service.deleteRelaySystemObjects(NodeId("root")).either.runNow must beLeft
    }
  }

  "Deleting a node" should {
    "delete the system objects that remain from a failed demotion, when it is already a simple node" in {
      val rudder = new Rudder
      val node   = new MockNodes(mockTenants).nodeFactRepo.get(NodeId("node1")).notOptional("node must exist for the test").runNow
      new DeletePolicyServerPolicies(rudder.service)
        .run(relay, Some(node.modify(_.id).setTo(relay)), Set(AcceptedInventory))
        .runNow

      (node.rudderSettings.isPolicyServer must beFalse) and (rudder.objectsOf(relay) must beEqualTo(Nil))
    }
  }

  "Adding a policy server" should {
    "keep the one that is already in the list, with its networks" in {
      val servers = PolicyServers(PolicyServer(NodeId("root"), Nil), PolicyServer(relay, networks) :: Nil)
      val add     = PolicyServersUpdateCommand.Add(PolicyServer(relay, Nil))
      PolicyServerManagementService.applyOneCommand(servers, add).runNow must beEqualTo(servers)
    }
  }
}
