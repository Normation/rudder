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

import better.files.Resource
import com.normation.box.IOManaged
import com.normation.errors.*
import com.normation.inventory.domain.*
import com.normation.inventory.ldap.core.InventoryDit
import com.normation.inventory.ldap.provisioning.*
import com.normation.inventory.provisioning.fusion.FusionInventoryParser
import com.normation.inventory.provisioning.fusion.PreInventoryParserCheckConsistency
import com.normation.inventory.services.provisioning.DefaultInventoryParser
import com.normation.inventory.services.provisioning.InventoryDigestServiceV1
import com.normation.rudder.domain.Constants
import com.normation.rudder.domain.nodes.NodeState
import com.normation.rudder.domain.policies.PolicyMode
import com.normation.rudder.hooks.RunNuCommand.SudoRun
import com.normation.rudder.inventory.*
import com.normation.rudder.services.nodes.*
import com.normation.rudder.tenants.*
import com.normation.utils.StringUuidGeneratorImpl
import com.normation.zio.*
import com.softwaremill.quicklens.*
import java.security.Security
import org.bouncycastle.jce.provider.BouncyCastleProvider
import org.junit.runner.*
import org.specs2.matcher.MatchResult
import org.specs2.mutable.*
import org.specs2.runner.*
import org.specs2.specification.core.Fragments
import zio.*

/*
 * A node ID keeps the case of its first registration, and an ID that differs only by case is refused: LDAP ignores case,
 * so it would give access to the entries of the first node.
 */
@RunWith(classOf[JUnitRunner])
class NodeIdCaseTest extends Specification {
  sequential

  Security.addProvider(new BouncyCastleProvider())

  implicit val cc: ChangeContext = ChangeContext.newForRudder()
  implicit val qc: QueryContext  = QueryContext.systemQC

  val nodeId:      NodeId = NodeId("67e00959-ccda-430d-b6c2-ad1f3e89276a")
  val variant:     NodeId = NodeId("67E00959-CCDA-430D-B6C2-AD1F3E89276A")
  val root:        NodeId = Constants.ROOT_POLICY_SERVER_ID
  val rootVariant: NodeId = NodeId("ROOT")

  // a new directory and a new repository for each example
  class Rudder {
    val mock = new MockLdapFactStorage()

    def startRepository(storage: NodeFactStorage): CoreNodeFactRepository = {
      (for {
        tenants <- InMemoryTenantService.make(Nil)
        repo    <- CoreNodeFactRepository.make(
                     storage,
                     NoopGetNodesBySoftwareName,
                     tenants,
                     new DefaultTenantCheckLogic(tenants),
                     Chunk.empty
                   )
      } yield repo).runNow
    }

    val repo: CoreNodeFactRepository = startRepository(mock.nodeFactStorage)

    private val processor = new InventoryProcessor(
      new DefaultInventoryParser(
        new FusionInventoryParser(new StringUuidGeneratorImpl(), Nil, Nil, ignoreProcesses = false),
        Seq(new PreInventoryParserCheckConsistency)
      ),
      new NodeFactInventorySaver(repo, CheckOsType :: new LastInventoryDate() :: AddIpValues :: Nil, Nil),
      1,
      new InventoryDigestServiceV1(id => repo.get(id)(using QueryContext.systemQC, SelectNodeStatus.Accepted)),
      () => ZIO.unit
    )

    def receive(inventory: String): InventoryProcessStatus = {
      def stream(name: String) = IOManaged.make(Resource.getAsStream(name))(_.close())
      processor
        .saveInventoryInternal(
          SaveInventoryInfo(
            inventory,
            stream(s"certificates/${inventory}.ocs"),
            stream(s"certificates/${inventory}.ocs.sign"),
            IOManaged.make(true)(_ => ())
          )
        )
        .runNow
    }

    // the three LDAP entries of a node: settings, pending inventory, accepted inventory
    def entries(id: NodeId): List[Option[String]] = {
      def inventory(dit: InventoryDit) = dit.NODES.NODE.dn(id.value)
      List(mock.nodeDit.NODES.NODE.dn(id.value), inventory(mock.pendingDIT), inventory(mock.acceptedDIT)).map(dn =>
        Option(mock.testServer.getEntry(dn.toString)).map(_.toLDIFString)
      )
    }

    def knownIds(): Set[NodeId] = repo.getAll()(using qc, SelectNodeStatus.Any).runNow.keySet.toSet

    def registerPending(): InventoryProcessStatus = receive("linux-cfe-sign-cert")

    def registerAccepted(): Unit = {
      registerPending()
      (for {
        _ <- repo.changeStatus(nodeId, AcceptedInventory)
        n <- repo.get(nodeId).notOptional("node must exist for the test")
        _ <- repo.save(NodeFact.fromMinimal(n.modify(_.rudderSettings.policyMode).setTo(Some(PolicyMode.Audit))))(using
               cc,
               SelectFacts.none
             )
      } yield ()).runNow
    }

    // a pending node in LDAP that the repository does not know, copied from an accepted one
    def storeInLdapOnly(id: NodeId, from: NodeId): Unit = {
      implicit val attrs: SelectFacts = SelectFacts.none
      (for {
        n <- mock.nodeFactStorage.getAccepted(from).notOptional("node must exist for the test")
        _ <- mock.nodeFactStorage.save(
               n.modify(_.id).setTo(id).modify(_.rudderSettings.status).setTo(PendingInventory)
             )(using SelectFacts.all)
      } yield ()).runNow
    }
  }

  // nothing changed in LDAP nor in memory, and the error names both IDs
  def isRefused(rudder: Rudder, id: NodeId)(action: => Option[String]): MatchResult[Any] = {
    val entries = rudder.entries(id)
    val ids     = rudder.knownIds()
    val error   = action

    (error must beSome(contain(id.value) and contain(id.value.toUpperCase))) and
    (rudder.entries(id) must beEqualTo(entries)) and
    (rudder.knownIds() must beEqualTo(ids))
  }

  // the error message, if it is an error
  def saveError(status: InventoryProcessStatus): Option[String] = status match {
    case InventoryProcessStatus.SaveError(_, _, err) => Some(err.fullMsg)
    case _                                           => None
  }

  def failure(change: IOResult[?]): Option[String] = change.either.runNow.left.toOption.map(_.fullMsg)

  "An inventory with an ID that differs only by case from a known node" should {
    val variants = List("node-id-case-other-uid", "node-id-case-other-key", "node-id-case-same-key")

    variants.foreach { inventory =>
      s"be refused when the node is accepted: ${inventory}" in {
        val rudder = new Rudder
        rudder.registerAccepted()
        isRefused(rudder, nodeId)(saveError(rudder.receive(inventory)))
      }

      s"be refused when the node is pending: ${inventory}" in {
        val rudder = new Rudder
        rudder.registerPending()
        isRefused(rudder, nodeId)(saveError(rudder.receive(inventory)))
      }
    }

    "be refused when the node is the root server" in {
      val rudder = new Rudder
      isRefused(rudder, root)(saveError(rudder.receive("node-id-case-root")))
    }

    "be accepted once the known node is deleted, and keep its own case" in {
      val rudder = new Rudder
      rudder.registerAccepted()
      rudder.repo.delete(nodeId).runNow
      (rudder.receive("node-id-case-same-key") must beAnInstanceOf[InventoryProcessStatus.Saved]) and
      (rudder.knownIds() must contain(variant)) and
      (rudder.knownIds() must not(contain(nodeId)))
    }
  }

  "A change that targets an ID that differs only by case from a known node" should {
    "be refused for a deletion" in {
      val rudder = new Rudder
      rudder.registerAccepted()
      isRefused(rudder, nodeId)(failure(rudder.repo.delete(variant)))
    }

    "be refused for a change of status" in {
      val rudder = new Rudder
      rudder.registerPending()
      isRefused(rudder, nodeId)(failure(rudder.repo.changeStatus(variant, AcceptedInventory)))
    }
  }

  // remove a node with the service, and return the ID on which the other changes (refusal steps, clean-up actions) ran
  def remove(repo: CoreNodeFactRepository, id: NodeId): (Either[RudderError, Option[CoreNodeFact]], List[NodeId]) = {
    (for {
      tenants <- InMemoryTenantService.make(Nil)
      changed <- Ref.make(List.empty[NodeId])
      refusal  = new UnitRefuseInventory {
                   override def name:                                                     String         = "test"
                   override def refuseOne(cnf: CoreNodeFact)(implicit cc: ChangeContext): IOResult[Unit] =
                     changed.update(cnf.id :: _)
                 }
      action   = new PostNodeDeleteAction {
                   override def run(nodeId: NodeId, info: Option[CoreNodeFact], status: Set[InventoryStatus])(implicit
                       cc: ChangeContext
                   ): UIO[Unit] = changed.update(nodeId :: _)
                 }
      actions <- Ref.make(List[PostNodeDeleteAction](action))
      check    = new DefaultTenantCheckLogic(tenants)
      manager  = new NewNodeManagerImpl(new ComposedNewNodeManager(repo, check, Nil, List(refusal), null), null)
      service  = new RemoveNodeServiceImpl(
                   new FactRemoveNodeBackend(repo),
                   repo,
                   null,
                   manager,
                   check,
                   actions,
                   "",
                   List.empty,
                   SudoRun.WithoutSudo
                 )
      res     <- service.removeNodePure(id).either
      ids     <- changed.get
    } yield (res, ids)).runNow
  }

  "Removing a node that the repository does not know" should {
    Fragments.foreach(List("a node" -> variant, "the root server" -> rootVariant)) {
      case (name, id) =>
        s"be refused before any other change when its ID differs only by case from ${name}" in {
          val rudder     = new Rudder
          rudder.registerAccepted()
          val (res, ids) = remove(rudder.repo, id)
          (res.left.map(_.fullMsg) must beLeft(contain("differs only by case"))) and (ids must beEqualTo(Nil))
        }
    }

    "delete the entries it still has in LDAP" in {
      val rudder     = new Rudder
      val unknown    = NodeId("1c2f0b1e-6d0e-4a55-9a43-1f1f6d1c0a01")
      rudder.registerAccepted()
      rudder.storeInLdapOnly(unknown, from = nodeId)
      val before     = rudder.entries(unknown).flatten
      val (res, ids) = remove(rudder.repo, unknown)
      (before must not(beEmpty)) and
      (res must beRight(beNone)) and
      (rudder.entries(unknown).flatten must beEmpty) and
      (ids must beEqualTo(List(unknown)))
    }
  }

  "Starting Rudder with IDs that differ only by case in LDAP" should {
    val storages = List[(String, MockLdapFactStorage => NodeFactStorage)](
      "bulk load"         -> (_.nodeFactStorage),
      "load node by node" -> (_.nodeFactStorageNodeByNode)
    )

    def states(nodes: Iterable[CoreNodeFact]): List[(NodeId, NodeState)] = {
      nodes.collect { case n if n.id.value.equalsIgnoreCase(nodeId.value) => (n.id, n.rudderSettings.state) }.toList
    }

    // real node accepted, variant pending, then restart
    def restartWithPendingVariant(): (Rudder, CoreNodeFactRepository) = {
      val rudder = new Rudder
      rudder.registerAccepted()
      rudder.storeInLdapOnly(variant, from = nodeId)
      (rudder, rudder.startRepository(rudder.mock.nodeFactStorage))
    }

    storages.foreach {
      case (name, storage) =>
        s"set both the accepted and the pending nodes to ignored: ${name}" in {
          val rudder = new Rudder
          rudder.registerAccepted()
          rudder.storeInLdapOnly(variant, from = nodeId)
          val facts  = storage(rudder.mock).loadAllCoreNodeFacts().runNow

          (states(facts.accepted.values) must beEqualTo(List((nodeId, NodeState.Ignored)))) and
          (states(facts.pending.values) must beEqualTo(List((variant, NodeState.Ignored)))) and
          (rudder.entries(nodeId).head.getOrElse("") must contain("state: ignored"))
        }

        // before variants were refused, the variant could be accepted while the settings kept the ID of the first inventory
        s"load the accepted node as ignored when only its settings have the other ID: ${name}" in {
          val rudder = new Rudder
          rudder.registerPending()
          rudder.mock.nodeFactStorage.changeStatus(variant, AcceptedInventory).runNow
          val facts  = storage(rudder.mock).loadAllCoreNodeFacts().runNow

          (states(facts.accepted.values) must beEqualTo(List((variant, NodeState.Ignored)))) and
          (states(facts.pending.values) must beEqualTo(Nil))
        }

        s"fail for the root server, and name the entry to remove and the ones to check: ${name}" in {
          val rudder   = new Rudder
          rudder.storeInLdapOnly(rootVariant, from = root)
          val error    = failure(storage(rudder.mock).loadAllCoreNodeFacts())
          val toRemove = rudder.mock.pendingDIT.NODES.NODE.dn(rootVariant.value).toString
          val toCheck  = List(rudder.mock.nodeDit.NODES.NODE.dn(root.value), rudder.mock.acceptedDIT.NODES.NODE.dn(root.value))

          // only the entry of the other system is to remove
          error must beSome(
            beMatching(s"(?s).*remove these entries [^:]*: [^.]*'${toRemove}'\\. .*") and
            not(beMatching("(?s).*remove these entries [^:]*: [^.]*nodeId=root,.*")) and
            contain(s"'${toCheck(0)}'") and
            contain(s"'${toCheck(1)}'")
          )
        }
    }

    "refuse any change on the pending node" in {
      val (rudder, repo) = restartWithPendingVariant()
      val entries        = rudder.entries(nodeId)
      val pending        = repo.get(variant)(using qc, SelectNodeStatus.Pending).notOptional("variant must be loaded").runNow
      val errors         = List(
        repo.changeStatus(variant, AcceptedInventory),
        repo.delete(variant),
        repo.setNodeState(variant, NodeState.Enabled),
        repo.setSecurityTag(variant, None)
      ).map(failure)

      (errors must contain(beSome[String]).foreach) and
      (rudder.entries(nodeId) must beEqualTo(entries)) and
      (repo.get(variant)(using qc, SelectNodeStatus.Pending).runNow must beEqualTo(Some(pending)))
    }

    "refuse to remove the pending node before any other change" in {
      val (rudder, repo) = restartWithPendingVariant()
      val entries        = rudder.entries(nodeId)
      val (res, ids)     = remove(repo, variant)
      // the way out is the deletion of the accepted node
      (res.left.map(_.fullMsg) must beLeft(contain(s"delete node '${nodeId.value}' in Rudder, which removes both nodes"))) and
      (ids must beEqualTo(Nil)) and
      (rudder.entries(nodeId) must beEqualTo(entries))
    }

    "remove both when the accepted node is deleted" in {
      val (rudder, repo) = restartWithPendingVariant()
      repo.delete(nodeId).runNow

      (rudder.entries(nodeId) must beEqualTo(List(None, None, None))) and
      (states(repo.getAll()(using qc, SelectNodeStatus.Any).runNow.values) must beEqualTo(Nil))
    }
  }
}
