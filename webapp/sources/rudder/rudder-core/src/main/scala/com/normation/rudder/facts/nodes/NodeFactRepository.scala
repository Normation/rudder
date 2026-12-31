/*
 *************************************************************************************
 * Copyright 2021 Normation SAS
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
import com.normation.inventory.services.core.ReadOnlySoftwareDAO
import com.normation.rudder.domain.Constants
import com.normation.rudder.domain.logger.NodeLoggerPure
import com.normation.rudder.domain.nodes.NodeAndServerIds
import com.normation.rudder.domain.nodes.NodeKind
import com.normation.rudder.domain.nodes.NodeState
import com.normation.rudder.tenants.*
import com.normation.zio.*
import com.softwaremill.quicklens.*
import scala.collection.MapView
import zio.*
import zio.concurrent.ReentrantLock
import zio.stream.ZStream
import zio.syntax.*

/*
 * NodeFactRepository is the main interface between Rudder user space and nodes. It manages
 * the whole persistence and consistency, efficient access to a (core) set of information on
 * nodes, and access permissions.
 *
 * The basic contract regarding performance is that:
 * - saving things is slow and accounts for the consistency of data view,
 * - view on the subset of node fact that matches minimal API / core node fact is fast (~in memory map)
 * - access to other data is slow and need a cold storage retrieval
 *
 *
 * The typical use case we need to be able to handle:
 * - save a new inventory (full node fact, pending)
 * - save an inventory update
 * - save the audit mode change or node scheduling
 * - save a new property
 *
 * Getting:
 * - fast access to node code info for [computing compliance, access to node main inventory variable, display node info...]
 * - get the whole inventory APART software and process (b/c too slow)
 * - get only software for the node
 *
 * Note: is it not the same to retrieve "most of nodefact" and "node fact", because we can have extreme performance
 * impacts for just some, rarely used (or use only on some nodes), information. Typically:
 * - software ;
 * - process ;
 * - some hardware information on very complex harware.
 * And in all case,
 *
 */
trait NodeFactRepository {
  /*
   * Add a call back that will be called when a change occurs.
   * The callbacks are not ordered and not blocking and will have a short time-out
   * on them, the caller will need to manage that constraint.
   */
  def registerChangeCallbackAction(callback: NodeFactChangeEventCallback): IOResult[Unit]

  /*
   * Get the status of the node, or None if it is not found.
   */
  def getStatus(id: NodeId)(implicit qc: QueryContext): IOResult[Option[InventoryStatus]]

  /*
   * Translation between old inventory status and new SelectNodeStatus for IOResult methods
   */
  def statusCompat[A](status: InventoryStatus, f: (QueryContext, SelectNodeStatus) => IOResult[A])(implicit
      qc: QueryContext
  ): IOResult[A] = {
    status match {
      case AcceptedInventory => f(qc, SelectNodeStatus.Accepted)
      case PendingInventory  => f(qc, SelectNodeStatus.Pending)
    }
  }

  /*
   * Translation between old inventory status and new SelectNodeStatus for IOStream methods
   */
  def statusStreamCompat[A](status: InventoryStatus, f: (QueryContext, SelectNodeStatus) => IOStream[A])(implicit
      qc: QueryContext
  ): IOStream[A] = {
    status match {
      case AcceptedInventory => f(qc, SelectNodeStatus.Accepted)
      case PendingInventory  => f(qc, SelectNodeStatus.Pending)
    }
  }

  /*
   * Get the number of active managed nodes visible in the given security context.
   * This should be made fast, because it's typically used in license check (use `systemQC`
   * there to get the non-tenant-scoped, global count).
   */
  def getNumberOfManagedNodes()(using qc: QueryContext): IOResult[Int]

  /*
   * Get the ids of the policy servers (root and relays) among accepted nodes,
   * restricted to what the query context allows to see.
   */
  def getPolicyServers()(implicit qc: QueryContext): IOResult[Set[NodeId]] = {
    getAll()(using qc, SelectNodeStatus.Accepted).map(_.collect {
      case (id, n) if n.rudderSettings.isPolicyServer => id
    }.toSet)
  }

  /*
   * Get the accepted node ids and policy server visible in the query context.
   * Used for target resolution.
   */
  def getNodeAndServerIds()(implicit qc: QueryContext): IOResult[NodeAndServerIds] = {
    getAll()(using qc, SelectNodeStatus.Accepted).map(NodeAndServerIds.fromFacts(_))
  }

  // the tenant tag of each accepted node visible in the query context
  def getNodeSecurityTags()(implicit qc: QueryContext): IOResult[MapView[NodeId, Option[SecurityTag]]] = {
    getAll()(using qc, SelectNodeStatus.Accepted).map(_.mapValues(_.rudderSettings.security))
  }

  // the accepted nodes visible in the query context
  def getVisibleNodes()(implicit qc: QueryContext): IOResult[VisibleNodes] = {
    if (qc.accessGrant == TenantAccessGrant.All) VisibleNodes.All.succeed
    else getNodeAndServerIds().map(v => VisibleNodes.Only(v.nodeIds))
  }

  /*
   * Get node on given status
   */
  def get(
      nodeId: NodeId
  )(implicit qc: QueryContext, status: SelectNodeStatus = SelectNodeStatus.Any): IOResult[Option[CoreNodeFact]]

  def getCompat(nodeId: NodeId, status: InventoryStatus)(implicit qc: QueryContext): IOResult[Option[CoreNodeFact]] = {
    statusCompat(status, (qc, s) => get(nodeId)(using qc, s))
  }

  /*
   * Return the node fact corresponding to the given node id with
   * the fields from select mode "ignored" set to empty.
   */
  def slowGet(nodeId: NodeId)(implicit
      qc:     QueryContext,
      status: SelectNodeStatus = SelectNodeStatus.Any,
      attrs:  SelectFacts = SelectFacts.default
  ): IOResult[Option[NodeFact]]

  def slowGetCompat(nodeId: NodeId, status: InventoryStatus, attrs: SelectFacts)(implicit
      qc: QueryContext
  ): IOResult[Option[NodeFact]] = {
    statusCompat(status, (qc, s) => slowGet(nodeId)(using qc, s, attrs))
  }

  def getNodesBySoftwareName(softName: String)(using qc: QueryContext): IOResult[List[(NodeId, Software)]]

  /*
   * get all node facts.
   * SelectStatus allows to choose which nodes are retrieved (pending, accepted, all).
   * For that methods to be the most effecient possible, it is deeply bounded to implementation
   * and will just return the underline cached immutable map.
   */
  def getAll()(implicit
      qc:     QueryContext,
      status: SelectNodeStatus = SelectNodeStatus.Accepted
  ): IOResult[MapView[NodeId, CoreNodeFact]]

  def getAllCompat(status: InventoryStatus, attrs: SelectFacts)(implicit
      qc: QueryContext
  ): IOResult[MapView[NodeId, CoreNodeFact]] = {
    statusCompat(status, (qc, s) => getAll()(using qc, s))
  }

  /*
   * A version of getAll that allows to retrieve attributes out of CoreNodeFact at the
   * price of a round trip to the cold storage.
   * Implementation must be smart and ensure that if attrs == SelectFacts.none,
   * then it reverts back to the quick version.
   */
  def slowGetAll()(implicit
      qc:     QueryContext,
      status: SelectNodeStatus = SelectNodeStatus.Accepted,
      attrs:  SelectFacts = SelectFacts.default
  ): IOStream[NodeFact]

  def slowGetAllCompat(status: InventoryStatus, attrs: SelectFacts)(implicit qc: QueryContext): IOStream[NodeFact] = {
    statusStreamCompat(status, (qc, s) => slowGetAll()(using qc, s, attrs))
  }

  ///// changes /////

  /*
   * Save (create or override) a core node fact
   * Use "updateInventory` if you want to save in pending, it's likely what you want.
   *
   * Not that the diff is only done on the core properties.
   * Security tag, status and kind are only used when the node is created. For an existing node they are kept as they are, and
   * change with `setSecurityTag`, `changeStatus` and `changeKind`.
   */
  def save(
      nodeFact: NodeFact
  )(implicit cc: ChangeContext, attrs: SelectFacts = SelectFacts.all): IOResult[NodeFactChangeEventCC]

  /*
   * A simpler version of save for CoreNodeFacts
   */
  def save(nodeFact: CoreNodeFact)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] = {
    save(NodeFact.fromMinimal(nodeFact))(using cc, SelectFacts.none)
  }

  /*
   * Changing the node state is special: ignoring it must by-pass consistency checks to allow to remove nodes
   */
  def setNodeState(nodeId: NodeId, state: NodeState)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC]

  /*
   * Define security tag for the node if change context allows it.
   */
  def setSecurityTag(nodeId: NodeId, tag: Option[SecurityTag])(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC]

  /*
   * Save the full node fact.
   * If some fields are marked as ignored, they must not be updated by the persistence layer
   * (it's up to it to do it).
   *
   * Not sure it's interesting since we have "update inventory" ?
   */
  // def saveFull[A](nodeId: NodeId, fact: NodeFact)(implicit cc: ChangeContext, s: SelectFacts = SelectFacts.all): IOResult[Unit]

  /*
   * A method that will create in new node fact in pending, or
   * update inventory part of the node with that nodeId in
   * pending or in accepted.
   */
  def updateInventory(inventory: FullInventory, software: Option[Iterable[Software]])(implicit
      cc: ChangeContext
  ): IOResult[NodeFactChangeEventCC]

  /*
   * Promote a node to relay, or demote a relay to node.
   * `andThen` holds the changes that go with it (system groups, directives, rules, etc). It runs once the node is saved with its
   * new kind, and before the change event, because that event starts a policy generation. If it fails, the node keeps its new
   * kind, the event is sent, and the error is returned.
   * If the node already has that kind, `andThen` runs and the event is sent too: calling it again after an error completes the
   * change. So `andThen` must accept that some or all of its changes are already done.
   * `andThen` runs with the lock on node changes: it must not wait for another fiber that changes a node.
   * The kind of a node comes with system objects, so only an actor with access to all tenants can change it.
   */
  def changeKind(nodeId: NodeId, kind: NodeKind)(andThen: CoreNodeFact => IOResult[Unit])(implicit
      cc: ChangeContext
  ): IOResult[NodeFactChangeEventCC]

  /*
   * Change the status of the node with given id to given status.
   * - if the node is not found, an error is raised apart if target status is "delete"
   * - if the target status is the current one, this function does nothing
   * - if target status is "removed", persisted inventory is deleted
   */
  def changeStatus(nodeId: NodeId, into: InventoryStatus)(implicit
      cc: ChangeContext
  ): IOResult[NodeFactChangeEventCC]

  /*
   * Delete any reference to that node id.
   */
  def delete(nodeId: NodeId)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC]
}

/*
 * A partial in memory implementation of the NodeFactRepository that persist (for cold storage)
 * it's information in given backend.
 *
 * NodeFacts are split in two parts:
 * - CoreNodeFacts are kept in memory which allows for fast lookup and search on main attributes
 * - full NodeFacts are retrieved from cold storage on demand.
 *
 * The following operation are always persisted in cold storage and will be blocking:
 * - create a new node fact
 * - update an existing one
 * - change status of a node
 * - delete a node.
 *
 * Core node facts info are always saved.
 * To be more precise on what is retrieved or saved for non-core nodeFact, you can use the `SelectFacts`
 * parametrization which will restraint get/save only the specified info.
 *
 * Once initialized, that repository IS the truth for CoreNodeFact info. No change done by
 * an other mean in the cold storage will be visible from Rudder without an explicit
 * `fetchAndSync` call.
 * Moreover, that repository is in charge to ensure consistency of states for nodes.
 * Consequently, any change in a nodes must go through that repository, from inventory updates to
 * node acceptation or properties setting.
 *
 * For change, that repos try to ensure that the backend does commit the change before having it done
 * in memory. That arch does not scale to many backend, since once there is more than one, compensation
 * strategy must be put into action to compensate for errors (see zio-workflow for that kind of things).
 *
 */
object CoreNodeFactRepository {

  // the changes of a node fact that `CoreNodeFactRepository#internalSave` writes
  private enum NodeChange(val id: NodeId) {
    case Save(node: NodeFact)                                                             extends NodeChange(node.id)
    case SetTag(nodeId: NodeId, tag: Option[SecurityTag])                                 extends NodeChange(nodeId)
    case SetKind(nodeId: NodeId, kind: NodeKind, andThen: CoreNodeFact => IOResult[Unit]) extends NodeChange(nodeId)
  }

  val defaultSavePreChecks = {
    def checkRootProperties(node: NodeFact): IOResult[Unit] = {
      // use cats validation
      import cats.data.*
      import cats.implicits.*

      type ValidationResult = ValidatedNel[String, Unit]
      val ok = ().validNel

      def validateRoot(node: NodeFact): IOResult[Unit] = {
        // transform a validation result to a Full | Failure
        implicit class toIOResult(validation: ValidatedNel[String, List[Unit]]) {
          def toZIO: IOResult[Unit] = {
            validation.fold(
              nel => Inconsistency(nel.toList.mkString("; ")).fail,
              _ => ZIO.unit
            )
          }
        }

        val checks: List[NodeFact => ValidationResult] = List(
          (node: NodeFact) => { // root is enabled
            if (node.rudderSettings.state == NodeState.Enabled) ok
            else s"Root node must always be in '${NodeState.Enabled.name}' lifecycle state.".invalidNel
          },
          (node: NodeFact) => { // root is PolicyServer
            if (node.isPolicyServer) ok
            else "You can't change the 'policy server' nature of Root policy server".invalidNel
          },
          (node: NodeFact) => { // rootIsSystem
            if (node.isSystem) ok
            else "You can't change the 'system' nature of Root policy server".invalidNel
          },
          (node: NodeFact) => { // rootIsAccepted
            if (node.rudderSettings.status == AcceptedInventory) ok
            else "You can't change the 'status' of Root policy server, it must be accepted".invalidNel
          }
        )

        checks.traverse(_(node)).toZIO
      }

      ZIO.when(node.id == Constants.ROOT_POLICY_SERVER_ID)(validateRoot(node)).unit
    }

    def checkAgentKey(node: NodeFact): IOResult[Unit] = {
      SecurityToken.checkCertificateForNode(node.id, node.rudderAgent.securityToken)
    }

    Chunk(checkRootProperties(_), checkAgentKey(_))
  }

  def make(
      storage:          NodeFactStorage,
      softByName:       GetNodesBySoftwareName,
      tenantService:    TenantService,
      tenantCheckLogic: TenantCheckLogic,
      callbacks:        Chunk[NodeFactChangeEventCallback],
      savePreChecks:    Chunk[NodeFact => IOResult[Unit]] = defaultSavePreChecks // that should really be used apart in some tests
  ): IOResult[CoreNodeFactRepository] = for {
    _    <- InventoryDataLogger.debug("Getting node info for node fact repos")
    all  <- storage.loadAllCoreNodeFacts()
    _    <- InventoryDataLogger.debug("Creating node fact repos")
    repo <- make(storage, softByName, tenantService, tenantCheckLogic, all.pending, all.accepted, callbacks, savePreChecks)
  } yield {
    repo
  }

  def make(
      storage:          NodeFactStorage,
      softByName:       GetNodesBySoftwareName,
      tenantService:    TenantService,
      tenantCheckLogic: TenantCheckLogic,
      pending:          Map[NodeId, CoreNodeFact],
      accepted:         Map[NodeId, CoreNodeFact],
      callbacks:        Chunk[NodeFactChangeEventCallback],
      savePreChecks:    Chunk[NodeFact => IOResult[Unit]]
  ): UIO[CoreNodeFactRepository] = for {
    p    <- Ref.make(pending)
    a    <- Ref.make(accepted)
    lock <- ReentrantLock.make()
    cbs  <- Ref.make(callbacks)
  } yield {
    new CoreNodeFactRepository(storage, softByName, tenantService, tenantCheckLogic, p, a, cbs, savePreChecks, lock)
  }

  // a version for tests
  def makeNoop(
      accepted:      Map[NodeId, CoreNodeFact],
      pending:       Map[NodeId, CoreNodeFact] = Map(),
      callbacks:     Chunk[NodeFactChangeEventCallback] = Chunk.empty,
      savePreChecks: Chunk[NodeFact => IOResult[Unit]] = Chunk.empty
  ): UIO[CoreNodeFactRepository] = for {
    tr   <- InMemoryTenantService.make(Nil)
    repo <- make(
              NoopFactStorage,
              NoopGetNodesBySoftwareName,
              tr,
              new DefaultTenantCheckLogic(tr),
              pending,
              accepted,
              callbacks,
              savePreChecks
            )
  } yield repo
}

// we have some specialized services / materialized view for complex queries. Implementation can manage cache and
// react to callbacks (update events) to manage consistency
trait GetNodesBySoftwareName {
  def apply(softName: String): IOResult[List[(NodeId, Software)]]
}

object NoopGetNodesBySoftwareName extends GetNodesBySoftwareName {
  override def apply(softName: String): IOResult[List[(NodeId, Software)]] = Nil.succeed
}

// default implementation is just a proxy on top of software dao
class SoftDaoGetNodesBySoftwareName(val softwareDao: ReadOnlySoftwareDAO) extends GetNodesBySoftwareName {
  override def apply(softName: String): IOResult[List[(NodeId, Software)]] = {
    softwareDao.getNodesBySoftwareName(softName)
  }
}

/*
 * The core node fact repository save:
 * - CoreNodeFact in a local map that is always in sync with persisted layers
 * - extension data (for inventory) in external caches
 *
 * It also provide et default implementation for getting/saving CoreNodeFact and Full facts
 * thanks to the provided NodeFactStorage. Other getter/saver will need to be implemented
 * by your own.
 *
 * Rudder server (id=root) is special among nodes. It can be disabled, non system, deleted, etc.
 */
class CoreNodeFactRepository(
    storage:          NodeFactStorage,
    softwareByName:   GetNodesBySoftwareName,
    tenantService:    TenantService,
    tenantCheckLogic: TenantCheckLogic,
    pendingNodes:     Ref[Map[NodeId, CoreNodeFact]],
    acceptedNodes:    Ref[Map[NodeId, CoreNodeFact]],
    callbacks:        Ref[Chunk[NodeFactChangeEventCallback]],
    savePreChecks:    Chunk[NodeFact => IOResult[Unit]],
    lock:             ReentrantLock,
    cbTimeout:        zio.Duration = 5.seconds
) extends NodeFactRepository {
  import CoreNodeFactRepository.NodeChange
  import NodeFactChangeEvent.*

  // number of accepted, enabled nodes
  private def countEnabled(nodes: Map[NodeId, CoreNodeFact]) = nodes.count(_._2.rudderSettings.state.isEnabled)
  // accepted policy servers (root and relays) - there are always very few of them
  private def collectPolicyServers(nodes: Map[NodeId, CoreNodeFact]) = {
    nodes.collect { case (id, n) if n.rudderSettings.isPolicyServer => id }.toSet
  }
  private val enabledNodes: Ref[Int] = (for {
    n <- acceptedNodes.get
    r <- Ref.make(countEnabled(n))
  } yield r).runNow
  private val policyServers: Ref[Set[NodeId]] = (for {
    n <- acceptedNodes.get
    r <- Ref.make(collectPolicyServers(n))
  } yield r).runNow

  // refresh the caches derived from accepted nodes; must be called after any mutation of acceptedNodes
  private def updateDerivedCaches(): UIO[Unit] = {
    for {
      n <- acceptedNodes.get
      _ <- enabledNodes.set(countEnabled(n))
      _ <- policyServers.set(collectPolicyServers(n))
    } yield ()
  }

  // debug log
//  (for {
//    p <- pendingNodes.get.map(_.values.map(_.id.value).mkString(", "))
//    a <- acceptedNodes.get.map(_.values.map(_.id.value).mkString(", "))
//    _ <- InventoryDataLogger.debug(s"Loaded node fact repos with: \n - pending: ${p} \n - accepted: ${a}")
//  } yield ()).runNow

  override def registerChangeCallbackAction(
      callback: NodeFactChangeEventCallback
  ): IOResult[Unit] = {
    callbacks.update(_.appended(callback))
  }

  /*
   * This method will need some thoughts:
   * - do we want to fork and timeout each callbacks ? likely so
   * - do we want to parallel exec them ? likely so, the user can build his own callback sequencer callback if he wants
   */
  private[nodes] def runCallbacks(e: NodeFactChangeEventCC): UIO[Unit] = {
    for {
      cs <- callbacks.get
      _  <- ZIO
              .foreachParDiscard(cs) { cb =>
                cb.run(e)
                  .timeout(cbTimeout)
                  .catchAll(ex => {
                    NodeLoggerPure
                      .error(
                        s"Error when executing callback '${cb.name}' on node change event ${e.event.debugString}': ${ex.fullMsg}"
                      )
                  })
              }
              .forkDaemon
    } yield ()
  }

  override def getStatus(id: NodeId)(implicit qc: QueryContext): IOResult[Option[InventoryStatus]] = {
    getOnRef(acceptedNodes, id).flatMap {
      case None =>
        getOnRef(pendingNodes, id).flatMap {
          case None => None.succeed
          case _    => Some(PendingInventory).succeed
        }
      case _    => Some(AcceptedInventory).succeed
    }
  }

  private[nodes] def getOnRef(ref: Ref[Map[NodeId, CoreNodeFact]], nodeId: NodeId)(implicit
      qc: QueryContext
  ): IOResult[Option[CoreNodeFact]] = {
    tenantCheckLogic.getMapView(ref, nodeId)
  }

  /*
   * Require to re-sync from cold storage cache info.
   * It will lead to a diff and subsequent callbacks for any changes
   */
  def fetchAndSync(nodeId: NodeId)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] = {
    implicit val attrs: SelectFacts = SelectFacts.default
    if (cc.accessGrant.isNone) NodeFactChangeEventCC(NodeFactChangeEvent.Noop(nodeId, attrs), cc).succeed
    else {
      for {
        a    <- storage.getAccepted(nodeId)
        p    <- storage.getPending(nodeId)
        c    <- get(nodeId)(using cc.toQC, SelectNodeStatus.Any)
        diff <- (a, p, c) match {
                  case (None, None, _)    => delete(nodeId)
                  case (None, Some(x), _) =>
                    saveOn(pendingNodes, x.toCore).map { e =>
                      e.updateWith(StorageChangeEventSave.Created(x, attrs))
                        .toChangeEvent(nodeId, PendingInventory, cc)
                    }
                  case (Some(x), _, _)    =>
                    saveOn(acceptedNodes, x.toCore).map { e =>
                      e.updateWith(StorageChangeEventSave.Created(x, attrs))
                        .toChangeEvent(nodeId, AcceptedInventory, cc)
                    }
                }
      } yield diff
    }
  }

  override def getNumberOfManagedNodes()(using qc: QueryContext): IOResult[Int] = {
    // fast path: admin (and everyone when the tenant feature is disabled) uses the precomputed global count
    if (qc.accessGrant == TenantAccessGrant.All) enabledNodes.get
    else acceptedNodes.get.map(ns => countEnabled(ns.filter { case (_, n) => qc.accessGrant.canSee(n) }))
  }

  override def getNodeAndServerIds()(implicit qc: QueryContext): IOResult[NodeAndServerIds] = {
    for {
      nodes   <- getAll()(using qc, SelectNodeStatus.Accepted).map(_.keys.toSet)
      servers <- getPolicyServers()
    } yield NodeAndServerIds(nodeIds = nodes, serverIds = servers)
  }

  override def getPolicyServers()(implicit qc: QueryContext): IOResult[Set[NodeId]] = {
    for {
      ids     <- policyServers.get
      // there are very few policy servers: filtering them by visibility is cheap
      visible <- ZIO.filter(ids)(id => getOnRef(acceptedNodes, id).map(_.isDefined))
    } yield visible
  }

  override def get(
      nodeId: NodeId
  )(implicit qc: QueryContext, status: SelectNodeStatus = SelectNodeStatus.Any): IOResult[Option[CoreNodeFact]] = {
    status match {
      case SelectNodeStatus.Pending  =>
        getOnRef(pendingNodes, nodeId)
      case SelectNodeStatus.Accepted =>
        getOnRef(acceptedNodes, nodeId)
      case SelectNodeStatus.Any      =>
        getOnRef(acceptedNodes, nodeId).flatMap(opt => opt.fold(getOnRef(pendingNodes, nodeId))(Some(_).succeed))
    }
  }

  override def slowGet(
      nodeId: NodeId
  )(implicit qc: QueryContext, status: SelectNodeStatus, attrs: SelectFacts): IOResult[Option[NodeFact]] = {
    for {
      optCNF <- get(nodeId)(using qc, status)
      res    <- optCNF match {
                  case None    => None.succeed
                  case Some(v) =>
                    val fact = NodeFact.fromMinimal(v)
                    if (attrs == SelectFacts.none) {
                      Some(fact).succeed
                    } else {
                      (status match {
                        case SelectNodeStatus.Pending  => storage.getPending(nodeId)(using attrs)
                        case SelectNodeStatus.Accepted => storage.getAccepted(nodeId)(using attrs)
                        case SelectNodeStatus.Any      =>
                          storage.getAccepted(nodeId)(using attrs).flatMap {
                            case Some(x) => Some(x).succeed
                            case None    => storage.getPending(nodeId)(using attrs)
                          }
                      }).flatMap {
                        case None    =>
                          // here, we have the value in cache but not in cold storage.
                          // This is an inconsistency and likely going to pause problem latter on
                          // perhaps we should compensate, CoreNodeFactRepo should be the reference.
                          // At least log.
                          NodeLoggerPure.warn(
                            s"Inconsistency: node '${fact.fqdn}' [${fact.id.value}] was found in Rudder memory base but not in cold storage. " +
                            s"This is not supposed to be, perhaps cold storage was modified not through Rudder. This is likely to lead to consistency problem. " +
                            s"You should use Rudder API."
                          ) *> // in that case still return core fact
                          Some(fact).succeed
                        case Some(b) =>
                          Some(SelectFacts.mergeCore(v, b)(using attrs)).succeed
                      }
                    }
                }
    } yield tenantCheckLogic.flatMap(res)
  }

  private[nodes] def getAllOnRef[A](
      ref: Ref[Map[NodeId, CoreNodeFact]]
  )(implicit qc: QueryContext): IOResult[MapView[NodeId, CoreNodeFact]] = {
    tenantCheckLogic.filterMapView(ref)
  }

  override def getAll()(implicit qc: QueryContext, status: SelectNodeStatus): IOResult[MapView[NodeId, CoreNodeFact]] = {
    status match {
      case SelectNodeStatus.Pending  => getAllOnRef(pendingNodes)
      case SelectNodeStatus.Accepted => getAllOnRef(acceptedNodes)
      case SelectNodeStatus.Any      =>
        for {
          a <- getAllOnRef(pendingNodes)
          b <- getAllOnRef(acceptedNodes)
        } yield (a ++ b).toMap.view
    }
  }

  override def slowGetAll()(implicit qc: QueryContext, status: SelectNodeStatus, attrs: SelectFacts): IOStream[NodeFact] = {
    tenantCheckLogic.filterStream(
      if (attrs == SelectFacts.none) {
        ZStream.fromIterableZIO(getAll()(using qc, status).map(_.map(cnf => NodeFact.fromMinimal(cnf._2))))
      } else {
        status match {
          // here, the filtering could be forwarded to storage, but core node fact must check it in
          // all case, it's its responsibility
          case SelectNodeStatus.Pending  => storage.getAllPending()(using attrs)
          case SelectNodeStatus.Accepted => storage.getAllAccepted()(using attrs)
          case SelectNodeStatus.Any      => storage.getAllPending()(using attrs) ++ storage.getAllAccepted()(using attrs)
        }
      }
    )
  }

  override def getNodesBySoftwareName(softName: String)(using qc: QueryContext): IOResult[List[(NodeId, Software)]] = {
    for {
      res      <- softwareByName(softName)
      // the DAO returns (nodeId, software) for ALL nodes regardless of tenant: filter out the
      // ones the current security context can't see. Nodes unknown to the cache are only visible
      // to admins (same semantic as `canSee` on an absent/untagged object).
      accepted <- acceptedNodes.get
      pending  <- pendingNodes.get
    } yield {
      res.filter {
        case (id, _) =>
          accepted.get(id).orElse(pending.get(id)) match {
            case Some(nf) => qc.accessGrant.canSee(nf)
            case None     => qc.accessGrant.canSee(Option.empty[SecurityTag])
          }
      }
    }
  }

  /*
   * Save on the given ref the given CoreNodeFact. This method is dumb and won't
   * check for tenants, which should have been done before hand.
   */
  private def saveOn(ref: Ref[Map[NodeId, CoreNodeFact]], nodeFact: CoreNodeFact): IOResult[StorageChangeEventSave] = {
    ref
      .getAndUpdate(_ + ((nodeFact.id, nodeFact)))
      .map { old =>
        old.get(nodeFact.id) match {
          case Some(n) =>
            if (CoreNodeFact.same(n, nodeFact)) StorageChangeEventSave.Noop(nodeFact.id, SelectFacts.none)
            else StorageChangeEventSave.Updated(NodeFact.fromMinimal(n), NodeFact.fromMinimal(nodeFact), SelectFacts.none)
          case None    =>
            StorageChangeEventSave.Created(NodeFact.fromMinimal(nodeFact), SelectFacts.none)
        }
      }
  }

  private def deleteOn(ref: Ref[Map[NodeId, CoreNodeFact]], nodeId: NodeId)(implicit
      cc: ChangeContext
  ): IOResult[StorageChangeEventDelete] = {
    ref
      .modify(nodes => {
        nodes.get(nodeId) match {
          case None           => (Right(StorageChangeEventDelete.Noop(nodeId)), nodes)
          case Some(existing) =>
            // the decision is taken under the `Ref.modify`, so it must be effect-less
            tenantCheckLogic.manageDeletePure(existing) { n =>
              Right(StorageChangeEventDelete.Deleted(NodeFact.fromMinimal(n), SelectFacts.none))
            } match {
              case Left(err) => (Left(err), nodes)
              case Right(e)  => (Right(e), nodes.removed(nodeId))
            }
        }
      })
      .flatMap(ZIO.fromEither(_))
  }

  /*
   * Fail if the ID differs only by case from the one of another known node. LDAP ignores case, so any write or deletion with
   * that ID would change the entries of the other node.
   */
  private def refuseCaseVariant(nodeId: NodeId): IOResult[Unit] = {
    for {
      accepted <- acceptedNodes.get
      pending  <- pendingNodes.get
      // An accepted ID always wins: at boot, LDAP can hold a pending node with a variant of it.
      variantOf = {
        if (accepted.contains(nodeId)) None
        else {
          accepted.keysIterator
            .find(nodeId.isCaseVariantOf)
            .orElse(if (pending.contains(nodeId)) None else pending.keysIterator.find(nodeId.isCaseVariantOf))
        }
      }
      _        <- ZIO.foreachDiscard(variantOf) { known =>
                    val advice = {
                      // root can't be deleted, so there is no legitimate change to describe for it
                      if (known == Constants.ROOT_POLICY_SERVER_ID) ""
                      else if (pending.contains(nodeId)) {
                        s", then delete node '${known.value}' in Rudder, which removes both nodes, and accept the legitimate one again"
                      } else {
                        s". If the change is legitimate, delete node '${known.value}' in Rudder, then send a new inventory and " +
                        s"accept the node again"
                      }
                    }
                    val msg    = {
                      s"Security: node ID '${nodeId.value}' is refused because it differs only by case from the ID of existing " +
                      s"node '${known.value}'. Check which system uses that ID${advice}"
                    }
                    NodeLoggerPure.Security.error(msg) *> Inconsistency(msg).fail
                  }
    } yield ()
  }

  /*
   * Write the node fact given by a change, and send the change event. A `Save` on an existing node keeps its security tag, status
   * and kind: each of them has its own method, with its own checks.
   */
  private def internalSave(
      change: NodeChange
  )(implicit cc: ChangeContext, attrs: SelectFacts): IOResult[NodeFactChangeEventCC] = {
    ZIO.scoped(
      for {
        _                   <- lock.withLock
        // here we use system QueryContext to look up the node because we want to know if it exists for real, not
        // get a "none" because it was filtered-out for visibility
        core                <- get(change.id)(using QueryContext.systemQC)
        _                   <- refuseCaseVariant(change.id)
        pair                <- (change, core) match {
                                 // creation: everything comes from the request
                                 case (NodeChange.Save(x), None)                => (x, attrs).succeed
                                 case (NodeChange.Save(x), Some(y))             =>
                                   (
                                     x
                                       .modify(_.rudderSettings.security)
                                       .setTo(y.rudderSettings.security)
                                       .modify(_.rudderSettings.status)
                                       .setTo(y.rudderSettings.status)
                                       .modify(_.rudderSettings.kind)
                                       .setTo(y.rudderSettings.kind),
                                     attrs
                                   ).succeed
                                 // for other changes we only have the core node fact, so SelectFacts must be "none"
                                 case (NodeChange.SetTag(_, tag), Some(y))      =>
                                   (NodeFact.fromMinimal(y.modify(_.rudderSettings.security).setTo(tag)), SelectFacts.none).succeed
                                 case (NodeChange.SetKind(_, kind, _), Some(y)) =>
                                   val updated = NodeFact.fromMinimal(y.modify(_.rudderSettings.kind).setTo(kind))
                                   checkBeforeSave(updated).as((updated, SelectFacts.none))
                                 case (NodeChange.SetTag(id, _), None)          =>
                                   Inconsistency(s"Error: can not change tenant of missing node with Id '${id.value}'").fail
                                 case (NodeChange.SetKind(id, _, _), None)      =>
                                   Inconsistency(s"Error: can not change kind of missing node with Id '${id.value}'").fail
                               }
        (nodeFact, selected) = pair
        es                  <- tenantCheckLogic.manageSave(nodeFact, core.succeed, Container.none) { updated =>
                                 for {
                                   // first we persist on cold storage, which is more likely to fail. Plus, for history reason, some
                                   // mapping are not exactly isomorphic, and some normalization can happen - for ex, for missing machine.
                                   s <- storage.save(updated)(using selected)
                                   // then, we get the actual thing that was saved from the save event
                                   up = s match {
                                          case StorageChangeEventSave.Created(node, _)             =>
                                            node
                                          case StorageChangeEventSave.Updated(oldNode, newNode, _) =>
                                            newNode
                                          case StorageChangeEventSave.Noop(nodeId, _)              =>
                                            updated
                                        }
                                   // then, we save that as the core node fact reference
                                   e <- nodeFact.rudderSettings.status match {
                                          case PendingInventory  => saveOn(pendingNodes, up.toCore)
                                          case AcceptedInventory => saveOn(acceptedNodes, up.toCore)
                                        }
                                   // finally, merge both events and return the final change event and run call backs on it
                                   es = changeEvent(change, up, s.updateWith(e).toChangeEvent(up.id, up.rudderSettings.status, cc))
                                   _ <- NodeLoggerPure.Details.Write.trace(s"Saved node event: ${es.event.debugDiff}")
                                   // update number of active nodes and policy servers
                                   _ <- updateDerivedCaches()
                                   _ <- (change match {
                                          case NodeChange.SetKind(_, _, andThen)         => andThen(up.toCore)
                                          case _: NodeChange.Save | _: NodeChange.SetTag => ZIO.unit
                                        }).ensuring(runCallbacks(es))
                                 } yield es
                               }
      } yield es
    )
  }

  // When the kind was already set, `andThen` can still change other objects, which need a policy generation: a `Noop` starts none.
  private def changeEvent(change: NodeChange, node: NodeFact, saved: NodeFactChangeEventCC): NodeFactChangeEventCC = {
    (change, saved.event) match {
      case (_: NodeChange.SetKind, _: Noop) => saved.modify(_.event).setTo(Updated(node, node, SelectFacts.none))
      case _                                => saved
    }
  }

  private def checkBeforeSave(nodeFact: NodeFact): IOResult[Unit] = ZIO.foreachDiscard(savePreChecks)(_(nodeFact))

  override def changeKind(nodeId: NodeId, kind: NodeKind)(andThen: CoreNodeFact => IOResult[Unit])(implicit
      cc: ChangeContext
  ): IOResult[NodeFactChangeEventCC] = {
    if (nodeId == Constants.ROOT_POLICY_SERVER_ID || kind == NodeKind.Root) {
      Inconsistency(s"Kind '${kind.name}' can't be set on node '${nodeId.value}': the kind of Rudder server can't change").fail
    } else {
      ZIO.scoped(
        for {
          _     <- lock.withLock
          // decided before the node is saved, else it would have its new kind without the system objects that go with it
          _     <- tenantCheckLogic.checkAdmin.chainError(
                     s"Kind of node '${nodeId.value}' can't be changed to '${kind.name}'"
                   )
          _     <- get(nodeId)(using cc.toQC, SelectNodeStatus.Accepted).notOptional(
                     s"Accepted node with ID '${nodeId.value}' was not found"
                   )
          event <- internalSave(NodeChange.SetKind(nodeId, kind, andThen))(using cc, SelectFacts.none)
        } yield event
      )
    }
  }

  override def setSecurityTag(nodeId: NodeId, tag: Option[SecurityTag])(implicit
      cc: ChangeContext
  ): IOResult[NodeFactChangeEventCC] = {
    internalSave(NodeChange.SetTag(nodeId, tag))(using cc, SelectFacts.none)
  }

  override def save(nodeFact: NodeFact)(implicit cc: ChangeContext, attrs: SelectFacts): IOResult[NodeFactChangeEventCC] = {
    checkBeforeSave(nodeFact) *>
    internalSave(NodeChange.Save(nodeFact))
  }

  override def setNodeState(nodeId: NodeId, state: NodeState)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] = {
    get(nodeId)(using cc.toQC)
      .notOptional(s"Node with ID '${nodeId.value}' was not found")
      .flatMap { n =>
        if (n.rudderSettings.state == state) NodeFactChangeEventCC(NodeFactChangeEvent.Noop(nodeId, SelectFacts.none), cc).succeed
        else {
          val updated = n.modify(_.rudderSettings.state).setTo(state)
          state match {
            // ignored by-pass consistency check so that we can remove a node form policy generation without deleting it,
            // even if the node is in some inconsistent state. It was already there so that ok.
            // We only authorize that for `Ignored`, not for all `NodeState.isEnabled == false`
            case NodeState.Ignored => internalSave(NodeChange.Save(NodeFact.fromMinimal(updated)))(using cc, SelectFacts.none)
            case _                 => save(updated)
          }
        }
      }
  }

  override def changeStatus(nodeId: NodeId, into: InventoryStatus)(implicit
      cc: ChangeContext
  ): IOResult[NodeFactChangeEventCC] = {
    if (nodeId == Constants.ROOT_POLICY_SERVER_ID && into != AcceptedInventory) {
      Inconsistency(s"Rudder server (id='root' must be accepted").fail
    } else {
      implicit val qc: QueryContext = cc.toQC
      ZIO.scoped(
        for {
          _ <- lock.withLock
          _ <- refuseCaseVariant(nodeId)
          _ <- storage.changeStatus(nodeId, into)
          e <-
            for {
              pending  <- getOnRef(pendingNodes, nodeId)
              accepted <- getOnRef(acceptedNodes, nodeId)
              e        <- (into, pending, accepted) match {
                            case (_, None, None)                       =>
                              Inconsistency(
                                s"Error: node '${nodeId.value}' was not found in rudder (neither pending nor accepted nodes"
                              ).fail
                            case (AcceptedInventory, None, Some(_))    =>
                              NodeFactChangeEventCC(Noop(nodeId, SelectFacts.none), cc).succeed
                            case (AcceptedInventory, Some(x), None)    =>
                              deleteOn(pendingNodes, nodeId) *> saveOn(
                                acceptedNodes,
                                x.modify(_.rudderSettings.status).setTo(AcceptedInventory)
                              ) *> NodeFactChangeEventCC(Accepted(NodeFact.fromMinimal(x), SelectFacts.none), cc).succeed
                            case (AcceptedInventory, Some(_), Some(_)) =>
                              deleteOn(pendingNodes, nodeId) *> NodeFactChangeEventCC(Noop(nodeId, SelectFacts.none), cc).succeed
                            case (PendingInventory, None, Some(x))     =>
                              deleteOn(acceptedNodes, nodeId) *> saveOn(
                                pendingNodes,
                                x.modify(_.rudderSettings.status).setTo(PendingInventory)
                              ) *> NodeFactChangeEventCC(
                                Deleted(NodeFact.fromMinimal(x), SelectFacts.none),
                                cc
                              ).succeed // not sure about the semantic here
                            case (PendingInventory, Some(_), None)     =>
                              NodeFactChangeEventCC(Noop(nodeId, SelectFacts.none), cc).succeed
                            case (PendingInventory, Some(_), Some(x))  =>
                              deleteOn(acceptedNodes, nodeId) *> NodeFactChangeEventCC(
                                Deleted(NodeFact.fromMinimal(x), SelectFacts.none),
                                cc
                              ).succeed
                          }
            } yield e
          _ <- updateDerivedCaches()
          _ <- runCallbacks(e)
        } yield e
      )
    }
  }

  override def delete(nodeId: NodeId)(implicit cc: ChangeContext): IOResult[NodeFactChangeEventCC] = {
    ZIO.scoped(
      for {
        _   <- lock.withLock
        // the tenant law is decided before the storage is touched: an invisible node is found, and refused
        cnf <- tenantCheckLogic
                 .decideDelete((qc: QueryContext) ?=> get(nodeId)(using qc, SelectNodeStatus.Any))
                 .map(_.map(_.value))
        // an unknown ID can still have entries in the storage, and nothing says which tenant they belong to
        _   <- ZIO.when(cnf.isEmpty) {
                 tenantCheckLogic.checkAdmin.chainError(
                   s"Node with ID '${nodeId.value}' was not found, and its possible remaining entries can't be deleted"
                 )
               }
        // after the tenant decision: the error message names the other node
        _   <- refuseCaseVariant(nodeId)
        s   <- storage.delete(nodeId)
        e   <- cnf match {
                 case Some(n) =>
                   if (n.rudderSettings.status == PendingInventory) {
                     deleteOn(pendingNodes, nodeId).map(_.updateWith(s).toChangeEvent(n, PendingInventory, cc))
                   } else {
                     deleteOn(acceptedNodes, nodeId).map(_.updateWith(s).toChangeEvent(n, AcceptedInventory, cc))
                   }
                 case None    => NodeFactChangeEventCC(NodeFactChangeEvent.Noop(nodeId, SelectFacts.all), cc).succeed
               }
        // storage ignores case, so it also deleted the entries of a pending variant loaded at boot
        _   <- pendingNodes.update(_.filterNot { case (id, _) => id.isCaseVariantOf(nodeId) })
        _   <- updateDerivedCaches()
        _   <- runCallbacks(e)
      } yield e
    )
  }

  override def updateInventory(inventory: FullInventory, software: Option[Iterable[Software]])(implicit
      cc: ChangeContext
  ): IOResult[NodeFactChangeEventCC] = {
    val nodeId = inventory.node.main.id
    implicit val attrs: SelectFacts  = if (software.isEmpty) SelectFacts.noSoftware else SelectFacts.all
    implicit val qc:    QueryContext = cc.toQC
    ZIO.scoped(
      for {
        _          <- lock.withLock
        optPending <- getOnRef(pendingNodes, nodeId)
        optFact    <- optPending match {
                        case Some(f) => Some(f).succeed
                        case None    => getOnRef(acceptedNodes, nodeId)
                      }
        fact        = optFact match {
                        case Some(f) =>
                          Some(NodeFact.updateFullInventory(NodeFact.fromMinimal(f), inventory, software))
                        case None    =>
                          // only people with full node rights can create node for now
                          if (cc.accessGrant == TenantAccessGrant.All) {
                            Some(NodeFact.newFromFullInventory(inventory, software))
                          } else {
                            None
                          }
                      }
        e          <- fact match {
                        case Some(f) => save(f) // save already runs callbacks
                        case None    =>
                          NodeLoggerPure.Security.warn(
                            s"Actor '${cc.actor.name}' does not have sufficient permission to create new nodes"
                          ) *>
                          NodeFactChangeEventCC(NodeFactChangeEvent.Noop(nodeId, attrs), cc).succeed
                      }
      } yield e
    )
  }
}
