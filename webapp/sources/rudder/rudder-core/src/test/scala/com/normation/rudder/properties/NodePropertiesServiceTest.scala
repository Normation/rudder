/*
 *************************************************************************************
 * Copyright 2027 Normation SAS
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

package com.normation.rudder.properties

import com.normation.errors.IOResult
import com.normation.inventory.domain.NodeId
import com.normation.rudder.MockGlobalParam
import com.normation.rudder.MockNodeGroups
import com.normation.rudder.MockNodes
import com.normation.rudder.domain.nodes.NodeGroupId
import com.normation.rudder.domain.properties.GenericProperty.*
import com.normation.rudder.domain.properties.NodeProperty
import com.normation.rudder.domain.properties.ResolvedNodePropertyHierarchy
import com.normation.rudder.facts.nodes.NodeFactRepository
import com.normation.rudder.tenants.ChangeContext
import com.normation.rudder.tenants.QueryContext
import com.normation.zio.*
import com.softwaremill.quicklens.*
import org.junit.runner.RunWith
import zio.*
import zio.test.*
import zio.test.junit.ZTestJUnitRunner

/*
 * The first save of node properties waits for the next one, or for `maxWait` if there is none in the meantime.
 */
class SlowFirstSaveRepository(
    nodeFactRepo:         NodeFactRepository,
    nodeProps:            Ref[Map[NodeId, ResolvedNodePropertyHierarchy]],
    groupProps:           Ref[Map[NodeGroupId, ResolvedNodePropertyHierarchy]],
    isFirst:              Ref[Boolean],
    val firstSaveStarted: Promise[Nothing, Unit],
    nextSaveDone:         Promise[Nothing, Unit],
    maxWait:              Duration
) extends InMemoryPropertiesRepository(nodeFactRepo, nodeProps, groupProps) {

  override def saveNodeProps(props: Map[NodeId, ResolvedNodePropertyHierarchy]): IOResult[Unit] = {
    isFirst.getAndSet(false).flatMap {
      case true  => firstSaveStarted.succeed(()) *> nextSaveDone.await.timeout(maxWait) *> super.saveNodeProps(props)
      case false => super.saveNodeProps(props) <* nextSaveDone.succeed(())
    }
  }
}

object SlowFirstSaveRepository {
  def make(nodeFactRepo: NodeFactRepository, maxWait: Duration): UIO[SlowFirstSaveRepository] = {
    for {
      nodeProps    <- Ref.make(Map.empty[NodeId, ResolvedNodePropertyHierarchy])
      groupProps   <- Ref.make(Map.empty[NodeGroupId, ResolvedNodePropertyHierarchy])
      isFirst      <- Ref.make(true)
      firstStarted <- Promise.make[Nothing, Unit]
      nextDone     <- Promise.make[Nothing, Unit]
    } yield new SlowFirstSaveRepository(nodeFactRepo, nodeProps, groupProps, isFirst, firstStarted, nextDone, maxWait)
  }
}

@RunWith(classOf[ZTestJUnitRunner])
class NodePropertiesServiceTest extends ZIOSpecDefault {

  implicit private val qc: QueryContext = QueryContext.testQC

  private val mockGlobalParam = new MockGlobalParam()
  private val mockNodes       = new MockNodes()
  private val mockNodeGroups  = new MockNodeGroups(mockNodes, mockGlobalParam)
  private val nodeFactRepo    = mockNodes.nodeFactRepo
  private val repo            = SlowFirstSaveRepository.make(nodeFactRepo, 500.millis).runNow
  private val service         = {
    new NodePropertiesServiceImpl(mockGlobalParam.paramsRepo, mockNodeGroups.groupsRepo, nodeFactRepo, repo)
  }

  private val nodeId   = MockNodes.node1.id
  private val property = NodeProperty("changedDuringUpdate", "new value".toConfigValue, None, None)

  private val saveProperty: IOResult[Unit] = {
    for {
      node <- nodeFactRepo.get(nodeId).notOptional(s"Node '${nodeId.value}' is missing")
      _    <- nodeFactRepo.save(node.modify(_.properties).using(_ :+ property))(using ChangeContext.newForRudder())
    } yield ()
  }

  override def spec: Spec[TestEnvironment & Scope, Any] = {
    suite("NodePropertiesService")(
      test("an update that started before a change does not overwrite the result of a later one") {
        for {
          early  <- service.updateAll().fork
          _      <- repo.firstSaveStarted.await // nodes are read at that point, without the property
          _      <- saveProperty
          _      <- service.updateAll()
          _      <- early.join
          result <- repo.getNodesProp(Set(nodeId), property.name)
        } yield assertTrue(result.get(nodeId).map(_.prop.value) == Some(property.value))
      }
    ) @@ TestAspect.withLiveClock
  }
}
