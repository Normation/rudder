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

package com.normation.rudder.repository

import com.normation.cfclerk.domain.TechniqueCategoryMetadata
import com.normation.cfclerk.domain.TechniqueName
import com.normation.errors.*
import com.normation.rudder.domain.nodes.NodeGroup
import com.normation.rudder.domain.nodes.NodeGroupCategory
import com.normation.rudder.domain.nodes.NodeGroupCategoryId
import com.normation.rudder.domain.policies.Directive
import com.normation.rudder.domain.policies.Rule
import com.normation.rudder.ncf.TechniqueVersionFiles
import com.normation.rudder.rule.category.RuleCategory
import com.normation.rudder.rule.category.RuleCategoryId
import com.normation.rudder.tenants.Authorized
import com.normation.rudder.tenants.ChangeContext
import com.normation.rudder.tenants.Container
import com.normation.rudder.tenants.HasSecurityTag
import com.normation.rudder.tenants.Lookup
import com.normation.rudder.tenants.QueryContext
import com.normation.rudder.tenants.SecurityTag
import com.normation.rudder.tenants.TenantTagLifecycle
import com.softwaremill.quicklens.*
import zio.*
import zio.syntax.*

/*
 * The decision part of the tenant-scoped writes, without writing, for an import that authorizes all its writes before
 * the first one. Only the tenant proxies implement them, with the stored objects and containers they read for the
 * write.
 *
 * A destination container is looked up in the stored ones first, with the system context, then in `pending`: the
 * containers the same import creates. A container that is in neither is an error.
 */

/*
 * A destination container as the law checks it: its id for messages and its tag. A container the same import creates
 * has the tag it declares there; its own creation is decided on its own.
 */
final case class DestinationContainer(debugId: String, security: Option[SecurityTag])

object DestinationContainer {

  def of[C: HasSecurityTag](c: C): DestinationContainer = DestinationContainer(c.debugId, c.security)

  /*
   * The destination: the stored container when `stored` finds it with the system context, checked by the law with the
   * actor's context; else the pending one; else an error naming `what`.
   */
  def resolve[C: HasSecurityTag](
      stored:  Lookup[C],
      pending: => Option[DestinationContainer],
      what:    => String
  ): IOResult[Container[DestinationContainer]] = {
    QueryContext.asSystem("the stored containers are the ground truth of the write law")(stored).flatMap {
      case Some(_) =>
        val container: Container[DestinationContainer] = stored.notOptional(s"${what} was not found").map(of(_))
        ZIO.succeed(container)
      case None    =>
        pending match {
          case Some(p) =>
            val container: Container[DestinationContainer] = p.succeed
            ZIO.succeed(container)
          case None    => Inconsistency(s"${what} was not found").fail
        }
    }
  }

  given HasSecurityTag[DestinationContainer] with {
    extension (a: DestinationContainer) {
      override def security:                                             Option[SecurityTag]  = a.security
      override def isSystem:                                             Boolean              = false
      override def tenantTagLifecycle:                                   TenantTagLifecycle   = TenantTagLifecycle.Monotonic
      override def debugId:                                              String               = a.debugId
      override def updateSecurityContext(security: Option[SecurityTag]): DestinationContainer =
        a.modify(_.security).setTo(security)
    }
  }
}

trait DirectiveWriteDecider {
  // a directive is saved under the active technique of `technique`, and never changes active technique
  def decideSaveDirective(directive: Directive, technique: TechniqueName, pending: TechniqueName => Option[DestinationContainer])(
      using cc: ChangeContext
  ): IOResult[Authorized[Directive]]
}

trait NodeGroupWriteDecider {
  // whether a write of the member list of `group` by the actor leaves the members of the stored group as they are
  // (false if absent); the other fields are compared by the caller
  def keepsStoredMembers(group: NodeGroup)(using cc: ChangeContext): IOResult[Boolean]

  def decideSaveGroup(group: NodeGroup, into: NodeGroupCategoryId, pending: NodeGroupCategoryId => Option[DestinationContainer])(
      using cc: ChangeContext
  ): IOResult[Authorized[NodeGroup]]

  def decideSaveGroupCategory(
      category: NodeGroupCategory,
      into:     NodeGroupCategoryId,
      pending:  NodeGroupCategoryId => Option[DestinationContainer]
  )(using cc: ChangeContext): IOResult[Authorized[NodeGroupCategory]]
}

trait RuleWriteDecider {
  // the rule goes into its `categoryId`
  def decideSaveRule(rule: Rule, pending: RuleCategoryId => Option[DestinationContainer])(using
      cc: ChangeContext
  ): IOResult[Authorized[Rule]]
}

trait RuleCategoryWriteDecider {
  def decideSaveRuleCategory(
      category: RuleCategory,
      into:     RuleCategoryId,
      pending:  RuleCategoryId => Option[DestinationContainer]
  )(using
      cc:       ChangeContext
  ): IOResult[Authorized[RuleCategory]]
}

// technique categories are identified by their path from the root, as in an archive
trait TechniqueFilesWriteDecider {
  def decideWriteTechniqueFiles(technique: TechniqueVersionFiles, pending: String => Option[DestinationContainer])(using
      cc: ChangeContext
  ): IOResult[Authorized[TechniqueVersionFiles]]
}

trait TechniqueCategoryWriteDecider {
  def decideSaveTechniqueCategory(
      path:     NonEmptyChunk[String],
      metadata: TechniqueCategoryMetadata,
      pending:  String => Option[DestinationContainer]
  )(using cc: ChangeContext): IOResult[Authorized[TechniqueCategoryMetadata]]
}
