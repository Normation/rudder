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

package com.normation.rudder.facts.nodes

import com.normation.errors.*
import com.normation.inventory.domain.*
import com.normation.inventory.ldap.core.FullInventoryRepositoryImpl
import com.normation.rudder.domain.Constants
import com.normation.rudder.domain.nodes.NodeKind
import com.normation.rudder.domain.nodes.NodeState
import com.normation.rudder.repository.ldap.ZioTReentrantLock
import com.normation.rudder.tenants.*
import com.normation.utils.StringUuidGeneratorImpl
import com.normation.zio.*
import com.softwaremill.quicklens.*
import com.unboundid.ldif.LDIFChangeRecord
import org.junit.runner.*
import org.specs2.mutable.*
import org.specs2.runner.*
import org.specs2.specification.core.Fragments
import zio.*
import zio.syntax.*

@RunWith(classOf[JUnitRunner])
class NodeKindChangeTest extends Specification {
  sequential

  implicit val cc:    ChangeContext = ChangeContext.newForRudder()
  implicit val qc:    QueryContext  = QueryContext.systemQC
  implicit val attrs: SelectFacts   = SelectFacts.none
  val nodeId:         NodeId        = NodeId("node1")

  // a new directory and a new repository for each example
  class Rudder {
    val mock = new MockLdapFactStorage()

    // what happened, in order
    val steps:  Ref[List[String]]            = Ref.make(List.empty[String]).runNow
    val events: Queue[NodeFactChangeEventCC] = Queue.unbounded[NodeFactChangeEventCC].runNow

    val zone:    TenantId              = TenantId("zoneA")
    val tenants: InMemoryTenantService = InMemoryTenantService.make(List(zone)).runNow

    val repo: CoreNodeFactRepository = (for {
      repo <- CoreNodeFactRepository.make(
                mock.nodeFactStorage,
                NoopGetNodesBySoftwareName,
                tenants,
                new DefaultTenantCheckLogic(tenants),
                Chunk(CoreNodeFactChangeEventCallback("test", e => steps.update(_ :+ "event") *> events.offer(e).unit))
              )
    } yield repo).runNow

    def storedNode(): NodeFact = mock.nodeFactStorage.getAccepted(nodeId).notOptional("node must be in LDAP").runNow

    // all the attributes that a client can write, their order is not relevant
    def storedEntry(): String = mock.testServer
      .getEntry(mock.nodeDit.NODES.NODE.dn(nodeId.value).toString)
      .toLDIFString
      .linesIterator
      .toList
      .sorted
      .mkString("\n")

    def knownNode(): CoreNodeFact = repo.get(nodeId).notOptional("node must be known").runNow

    def kinds(): (NodeKind, NodeKind) = (knownNode().rudderSettings.kind, storedNode().rudderSettings.kind)

    // the change that goes with the new kind, and the kind that other services see when it runs
    def recordStep(node: CoreNodeFact): IOResult[Unit] = {
      for {
        // callbacks run in another fiber: give time to an event that would be sent too early
        _       <- ZIO.sleep(200.millis)
        servers <- repo.getPolicyServers()
        _       <- steps.update(_ :+ s"${node.rudderSettings.kind.name}:${servers.contains(node.id)}")
      } yield ()
    }

    // callbacks are run in another fiber
    def waitForEvent(): NodeFactChangeEventCC = events.take.timeoutFail(Unexpected("no change event"))(10.seconds).runNow
  }

  "Storing a node with another kind" should {
    def save(rudder: Rudder, node: NodeFact): Either[RudderError, StorageChangeEventSave] = {
      rudder.mock.nodeFactStorage.save(node).either.runNow
    }
    def withKind(rudder: Rudder, kind: NodeKind) = rudder.storedNode().modify(_.rudderSettings.kind).setTo(kind)

    // an attribute that is not read back in node facts
    def setProtocol(rudder: Rudder): Unit = {
      rudder.mock.testServer.modify(
        s"dn: ${rudder.mock.nodeDit.NODES.NODE.dn(nodeId.value)}",
        "changetype: modify",
        "add: agentReportingProtocol",
        "agentReportingProtocol: HTTPS"
      ): Unit
    }

    "replace its LDAP entry and keep the other attributes" in {
      val rudder = new Rudder
      setProtocol(rudder)
      save(rudder, withKind(rudder, NodeKind.Relay))
      val relay  = (rudder.storedNode().rudderSettings.kind, rudder.storedEntry())
      save(rudder, withKind(rudder, NodeKind.Node))
      val node   = (rudder.storedNode().rudderSettings.kind, rudder.storedEntry())

      (relay._1 must beEqualTo(NodeKind.Relay)) and (relay._2 must contain("rudderPolicyServer")) and
      (relay._2 must contain("agentReportingProtocol: HTTPS")) and
      (node._1 must beEqualTo(NodeKind.Node)) and (node._2 must not(contain("rudderPolicyServer")))
    }

    "put the previous entry back when the inventory can't be saved" in {
      val rudder  = new Rudder
      import rudder.mock.*
      setProtocol(rudder)
      val before  = rudder.storedEntry()
      val storage = new LdapNodeFactStorage(
        ldap,
        nodeDit,
        inventoryDitService,
        ldapMapper,
        inventoryMapper,
        new ZioTReentrantLock("node-lock"),
        new FullInventoryRepositoryImpl(inventoryDitService, inventoryMapper, ldap, 100) {
          override def saveUserSetAttributes(node: NodeInventory): IOResult[Seq[LDIFChangeRecord]] = {
            Inconsistency("inventory is refused").fail
          }
        },
        softwareGet,
        softwareSave,
        new StringUuidGeneratorImpl()
      )
      val res     = storage.save(withKind(rudder, NodeKind.Relay)).either.runNow

      (res.left.map(_.fullMsg) must beLeft(contain("inventory is refused"))) and
      (rudder.storedEntry() must beEqualTo(before))
    }
  }

  "Saving a known node" should {
    "keep its kind" in {
      val rudder = new Rudder
      val relay  = rudder.knownNode().modify(_.rudderSettings.kind).setTo(NodeKind.Relay)
      rudder.repo.save(relay).runNow
      rudder.kinds() must beEqualTo((NodeKind.Node, NodeKind.Node))
    }
  }

  "Changing the kind of a node" should {
    "promote then demote it, with the other changes between the save and the event" in {
      val rudder = new Rudder
      rudder.repo.changeKind(nodeId, NodeKind.Relay)(rudder.recordStep).runNow
      rudder.waitForEvent()
      val relay  = rudder.kinds()
      rudder.repo.changeKind(nodeId, NodeKind.Node)(rudder.recordStep).runNow
      rudder.waitForEvent()

      (relay must beEqualTo((NodeKind.Relay, NodeKind.Relay))) and
      (rudder.kinds() must beEqualTo((NodeKind.Node, NodeKind.Node))) and
      (rudder.steps.get.runNow must beEqualTo(List("relay:true", "event", "node:false", "event")))
    }

    "run the other changes and send the event when the node already has it, to complete a change that failed" in {
      val rudder = new Rudder
      rudder.repo.changeKind(nodeId, NodeKind.Node)(rudder.recordStep).runNow
      val event  = rudder.waitForEvent().event

      // policy generation starts on that kind of event only
      (event must beAnInstanceOf[NodeFactChangeEvent.Updated]) and
      (rudder.steps.get.runNow must beEqualTo(List("node:false", "event")))
    }

    "keep the new kind, send the event and return the error when the other changes fail" in {
      val rudder = new Rudder
      val res    = rudder.repo.changeKind(nodeId, NodeKind.Relay)(_ => Inconsistency("groups failed").fail).either.runNow
      rudder.waitForEvent()

      (res.left.map(_.fullMsg) must beLeft(contain("groups failed"))) and
      (rudder.kinds() must beEqualTo((NodeKind.Relay, NodeKind.Relay)))
    }

    // it can write the node, but not the system objects that go with a kind
    "be refused to an actor limited to the tenant of the node, before any change" in {
      val rudder = new Rudder
      val tag    = SecurityTag.ByTenants(Chunk(rudder.zone))
      val actor  = cc.modify(_.accessGrant).setTo(TenantAccessGrant.ByTenants(Chunk(TenantAccess(rudder.zone))))
      (rudder.tenants.setTenantEnabled(true) *> rudder.repo.setSecurityTag(nodeId, Some(tag))).runNow
      rudder.steps.set(Nil).runNow

      val saved = {
        val updated = rudder.knownNode().modify(_.rudderSettings.state).setTo(NodeState.PreparingEOL)
        rudder.repo.save(NodeFact.fromMinimal(updated))(using actor, attrs).either.runNow
      }
      val res   = rudder.repo.changeKind(nodeId, NodeKind.Relay)(rudder.recordStep)(using actor).either.runNow

      (saved must beRight) and
      (res.left.map(_.fullMsg) must beLeft(contain("only allowed to an administrator"))) and
      (rudder.kinds() must beEqualTo((NodeKind.Node, NodeKind.Node))) and
      (rudder.steps.get.runNow.filter(_.startsWith("relay")) must beEqualTo(Nil))
    }

    "be refused for a pending node" in {
      val rudder = new Rudder
      rudder.repo.changeStatus(nodeId, PendingInventory).runNow
      val res    = rudder.repo.changeKind(nodeId, NodeKind.Relay)(rudder.recordStep).either.runNow

      (res.left.map(_.fullMsg) must beLeft(contain("Accepted node with ID 'node1' was not found"))) and
      (rudder.knownNode().rudderSettings.kind must beEqualTo(NodeKind.Node))
    }

    Fragments.foreach(List((Constants.ROOT_POLICY_SERVER_ID, NodeKind.Relay), (nodeId, NodeKind.Root))) {
      case (id, kind) =>
        s"be refused from '${id.value}' to ${kind.name}" in {
          val rudder = new Rudder
          val res    = rudder.repo.changeKind(id, kind)(rudder.recordStep).either.runNow

          (res.left.map(_.fullMsg) must beLeft(contain("the kind of Rudder server can't change"))) and
          (rudder.steps.get.runNow must beEqualTo(Nil))
        }
    }
  }
}
