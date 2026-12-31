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

package com.normation.rudder.services.nodes

import com.normation.errors.IOResult
import com.normation.eventlog.EventActor
import com.normation.inventory.domain.InventoryStatus
import com.normation.inventory.domain.NodeId
import com.normation.rudder.MockNodes
import com.normation.rudder.MockTenants
import com.normation.rudder.facts.nodes.CoreNodeFact
import com.normation.rudder.tenants.*
import com.normation.zio.*
import org.junit.runner.*
import org.specs2.mutable.*
import org.specs2.runner.*
import zio.*

/*
 * The tenant law of a node deletion is decided before any effect: an actor who can not delete the node changes
 * neither the node nor anything the clean-up actions own (keys, policies, relay system objects).
 */
@RunWith(classOf[JUnitRunner])
class RemoveNodeTenantTest extends Specification {

  sequential

  private val mockTenants = {
    val m = new MockTenants()
    m.tenantRepo.setTenantEnabled(true).runNow
    m
  }
  private val mockNodes   = new MockNodes(mockTenants)
  private val admin       = ChangeContext.newForRudder()

  private def actor(name: String, access: TenantAccess): ChangeContext =
    ChangeContext.newFor(EventActor(name), TenantAccessGrant.ByTenants(Chunk(access)))

  private val zoneA  = actor("zoneA", TenantAccess(TenantId("zoneA")))
  private val zoneB  = actor("zoneB", TenantAccess(TenantId("zoneB")))
  private val zoneBr = actor("zoneB read-only", TenantAccess(TenantId("zoneB"), TenantPermission.Read))

  // the nodes the clean-up actions ran for
  private val cleanedUp = Ref.make(List.empty[NodeId]).runNow
  mockNodes.removeNodeService.addPostNodeDeleteAction(new PostNodeDeleteAction {
    override def run(nodeId: NodeId, info: Option[CoreNodeFact], status: Set[InventoryStatus])(implicit
        cc: ChangeContext
    ): UIO[Unit] = cleanedUp.update(nodeId :: _)
  })

  private val node = MockNodes.node1.id
  mockNodes.nodeFactRepo.setSecurityTag(node, Some(SecurityTag.ByTenants(Chunk(TenantId("zoneB")))))(using admin).runNow

  private def exists(id: NodeId): Boolean = mockNodes.nodeFactRepo.get(id)(using QueryContext.systemQC).runNow.isDefined

  "A node deletion" should {
    "be refused to an actor who can not see the node, before any effect" in {
      val res = mockNodes.removeNodeService.removeNodePure(node)(using zoneA).either.runNow
      (res must beLeft) and (exists(node) must beTrue) and (cleanedUp.get.runNow must beEmpty)
    }

    "be refused to an actor with a read-only access to the node's tenant, before any effect" in {
      val res = mockNodes.removeNodeService.removeNodePure(node)(using zoneBr).either.runNow
      (res must beLeft) and (exists(node) must beTrue) and (cleanedUp.get.runNow must beEmpty)
    }

    "delete the node and clean up for an actor who can write the node's tenant" in {
      val res = mockNodes.removeNodeService.removeNodePure(node)(using zoneB).either.runNow
      (res.map(_.map(_.id)) must beRight(Some(node))) and (exists(node) must beFalse) and
      (cleanedUp.get.runNow must beEqualTo(List(node)))
    }
  }

  // its possible remaining entries in the storage have no known tenant
  "The deletion of an unknown ID" should {
    val unknown = NodeId("unknown-node")

    "be refused to an actor limited to some tenants, before any effect" in {
      cleanedUp.set(Nil).runNow
      val res = mockNodes.removeNodeService.removeNodePure(unknown)(using zoneB).either.runNow
      (res must beLeft) and (cleanedUp.get.runNow must beEmpty)
    }

    "not name the node of another tenant when the ID differs only by case from it" in {
      val other = MockNodes.node2.id
      val res   = mockNodes.removeNodeService.removeNodePure(NodeId(other.value.toUpperCase))(using zoneB).either.runNow
      (res must beLeft) and (res.left.map(_.fullMsg) must beLeft(not(contain(other.value))))
    }

    "clean up for an actor with access to all tenants" in {
      cleanedUp.set(Nil).runNow
      val res = mockNodes.removeNodeService.removeNodePure(unknown)(using admin).either.runNow
      (res must beRight(None)) and (cleanedUp.get.runNow must beEqualTo(List(unknown)))
    }
  }

  "A pending node refusal" should {
    val pending  = MockNodes.pendingNode1.id
    mockNodes.nodeFactRepo.setSecurityTag(pending, Some(SecurityTag.ByTenants(Chunk(TenantId("zoneB")))))(using admin).runNow
    // the nodes the refusal steps (group clean-up) ran for
    val refused  = Ref.make(List.empty[NodeId]).runNow
    val recorder = new UnitRefuseInventory {
      override def name: String = "record"
      override def refuseOne(cnf: CoreNodeFact)(implicit cc: ChangeContext): IOResult[Unit] = refused.update(cnf.id :: _)
    }
    // the hooks only run on acceptation
    val manager  = new ComposedNewNodeManager[Unit](mockNodes.nodeFactRepo, mockTenants.checkTenant, Nil, List(recorder), null)

    "be refused to an actor with a read-only access to the node's tenant, before the refusal steps" in {
      val res = manager.refuse(pending)(using zoneBr).either.runNow
      (res must beLeft) and (exists(pending) must beTrue) and (refused.get.runNow must beEmpty)
    }

    "refuse the node for an actor who can write the node's tenant" in {
      val res = manager.refuse(pending)(using zoneB).either.runNow
      (res.map(_.id) must beRight(pending)) and (exists(pending) must beFalse) and
      (refused.get.runNow must beEqualTo(List(pending)))
    }
  }
}
