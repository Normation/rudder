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

package com.normation.rudder.repository.ldap

import com.normation.GitVersion
import com.normation.cfclerk.domain.TechniqueName
import com.normation.eventlog.EventActor
import com.normation.rudder.domain.Constants
import com.normation.rudder.domain.Constants.ROOT_ACTIVE_TECHNIQUES
import com.normation.rudder.domain.nodes.NodeGroup
import com.normation.rudder.domain.nodes.NodeGroupId
import com.normation.rudder.domain.nodes.NodeGroupUid
import com.normation.rudder.domain.policies.ActiveTechniqueCategory
import com.normation.rudder.domain.policies.ActiveTechniqueCategoryId
import com.normation.rudder.domain.policies.DirectiveUid
import com.normation.rudder.domain.policies.PolicyTypes
import com.normation.rudder.domain.policies.Rule
import com.normation.rudder.domain.policies.RuleId
import com.normation.rudder.domain.policies.RuleUid
import com.normation.rudder.domain.properties.GlobalParameter
import com.normation.rudder.domain.properties.Visibility
import com.normation.rudder.tenants.ChangeContext
import com.normation.rudder.tenants.QueryContext
import com.normation.rudder.tenants.SecurityTag
import com.normation.rudder.tenants.TenantAccess
import com.normation.rudder.tenants.TenantAccessGrant
import com.normation.rudder.tenants.TenantId
import com.normation.rudder.tenants.TenantPermission
import com.normation.zio.*
import org.junit.runner.*
import org.specs2.mutable.*
import org.specs2.runner.*
import zio.Chunk

/**
 * Test import of a new technique library
 */
@RunWith(classOf[JUnitRunner])
class LdapRepositoryTenantTest extends Specification with SetupLdapRepositories {

  org.slf4j.LoggerFactory
    .getLogger("application.tenants")
    .asInstanceOf[ch.qos.logback.classic.Logger]
    .setLevel(ch.qos.logback.classic.Level.DEBUG)

  val zoneA   = QueryContext(EventActor("zoneA user"), TenantAccessGrant.ByTenants(Chunk(TenantAccess(TenantId("zoneA")))))
  val zoneB   = QueryContext(EventActor("zoneB user"), TenantAccessGrant.ByTenants(Chunk(TenantAccess(TenantId("zoneB")))))
  val zoneC   = QueryContext(EventActor("zoneC user"), TenantAccessGrant.ByTenants(Chunk(TenantAccess(TenantId("zoneC")))))
  // a user with read-only access on zoneA: it can read zoneA objects but not write them
  val zoneAro = QueryContext(
    EventActor("zoneA read-only user"),
    TenantAccessGrant.ByTenants(Chunk(TenantAccess(TenantId("zoneA"), TenantPermission.Read)))
  )
  val zoneABC = QueryContext(
    EventActor("zoneA+B+C user"),
    TenantAccessGrant.ByTenants(
      Chunk(TenantAccess(TenantId("zoneA")), TenantAccess(TenantId("zoneB")), TenantAccess(TenantId("zoneC")))
    )
  )

  val groupWithTenantId = NodeGroupId(NodeGroupUid("test-group-node1"))

  val rootCat = Constants.ROOT_GROUP_CATEGORY

  sequential

  // the tenant feature status does not matter for query. Perhaps it should?
  "[Groups] Whichever tenant plugin status, we" should {

    val targetWithNoTenants = {
      Set(
        "special:all_exceptPolicyServers",
        "special:all_policyServers",
        "special:all",
        "group:all-nodes-with-cfengine-agent",
        "group:test-group-node2",
        "group:test-group-node12",
        "group:test-group-node23",
        "group:AIXSystems"
      )
    }
    val targetWithTenantsA  = Set("group:test-group-node1")

    "have an admin with tenant=* able to see everything" in {
      given qc: QueryContext = QueryContext.systemQC
      roGroupRepo.getFullGroupLibrary().runNow.allTargets.values.map(_.debugId) must containTheSameElementsAs(
        targetWithNoTenants.toList ++ targetWithTenantsA
      )
    }

    // a rule whose target does not resolve in the actor's library displays as broken, so every tenant
    // needs the special targets
    "have a zoneA user see the `open-ro` special targets, and only its own group beside them" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getFullGroupLibrary().runNow.allTargets.values.map(_.debugId) must containTheSameElementsAs(
        List("special:all", "special:all_exceptPolicyServers", "special:all_policyServers") ++ targetWithTenantsA
      )
    }
  }

  // the tree is read on a specific ldap request, check it
  "[Rule categories] reading the tree" should {
    "give an admin every category" in {
      given qc: QueryContext = QueryContext.systemQC
      roRuleCategoryRepo.getRootCategory().runNow.childs.map(_.id.value) must containTheSameElementsAs(
        List("sharedCat", "adminOnlyCat")
      )
    }
    "give a zoneA user the `open-ro` ones, and only those" in {
      given qc: QueryContext = zoneA
      roRuleCategoryRepo.getRootCategory().runNow.childs.map(_.id.value) must beEqualTo(List("sharedCat"))
    }
  }

  // read-time filtering on the other read APIs (filtering depends only on the access grant,
  // not on the plugin status, so these are independent of the tenant feature being enabled)
  "[Groups] Reading groups" should {
    "have admin (tenant=*) see the zoneA group in getAll" in {
      given qc: QueryContext = QueryContext.systemQC
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beTrue
    }
    "have a zoneA user see the zoneA group in getAll" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beTrue
    }
    "have a zoneB user NOT see the zoneA group in getAll" in {
      given qc: QueryContext = zoneB
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beFalse
    }
    "have a zoneA user see the zoneA group as a single read (getNodeGroupOpt)" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow.map(_._1.id) must beSome(groupWithTenantId)
    }
    "have a zoneB user NOT see the zoneA group as a single read (getNodeGroupOpt)" in {
      given qc: QueryContext = zoneB
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow must beNone
    }
    "have a zoneA user see the zoneA group in getAllNodeIds" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getAllNodeIds().runNow.keySet.contains(groupWithTenantId) must beTrue
    }
    "have a zoneB user NOT see the zoneA group in getAllNodeIds" in {
      given qc: QueryContext = zoneB
      roGroupRepo.getAllNodeIds().runNow.keySet.contains(groupWithTenantId) must beFalse
    }
    "have a zoneB user NOT see the zoneA group in findGroupWithAnyMember" in {
      given qc: QueryContext = zoneB
      // the zoneA group's members, if any, must not leak to a zoneB user
      val membersOfZoneA =
        roGroupRepo.getNodeGroupOpt(groupWithTenantId)(using QueryContext.systemQC).runNow.map(_._1.serverList).getOrElse(Set())
      roGroupRepo.findGroupWithAnyMember(membersOfZoneA.toSeq).runNow.contains(groupWithTenantId) must beFalse
    }
  }

  // write operations on a group must be refused for a user that can't see it, whatever the plugin status
  "[Groups] Writing a group a user can't see" should {
    "refuse to delete it" in {
      given cc: ChangeContext = zoneB.newCC()
      woGroupRepo.delete(groupWithTenantId).either.runNow must beLeft
    }
    "refuse to move it" in {
      given cc: ChangeContext = zoneB.newCC()
      woGroupRepo.move(groupWithTenantId, rootCat).either.runNow must beLeft
    }
    "refuse to update its node list" in {
      given cc: ChangeContext = zoneB.newCC()
      woGroupRepo.updateDiffNodes(groupWithTenantId, Nil, Nil).either.runNow must beLeft
    }
    "still be visible to admin afterwards (it was not modified)" in {
      given qc: QueryContext = QueryContext.systemQC
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow.map(_._1.id) must beSome(groupWithTenantId)
    }
  }

  // a `r` (read-only) tenant access grants read but not write on that tenant's objects
  "[Groups] A read-only (r) tenant access" should {
    "allow to read the tenant's group (getNodeGroupOpt)" in {
      given qc: QueryContext = zoneAro
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow.map(_._1.id) must beSome(groupWithTenantId)
    }
    "allow to read the tenant's group (getAll)" in {
      given qc: QueryContext = zoneAro
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beTrue
    }
    "refuse to delete the tenant's group" in {
      given cc: ChangeContext = zoneAro.newCC()
      woGroupRepo.delete(groupWithTenantId).either.runNow must beLeft
    }
    "refuse to move the tenant's group" in {
      given cc: ChangeContext = zoneAro.newCC()
      woGroupRepo.move(groupWithTenantId, rootCat).either.runNow must beLeft
    }
    "refuse to update the tenant's group node list" in {
      given cc: ChangeContext = zoneAro.newCC()
      woGroupRepo.updateDiffNodes(groupWithTenantId, Nil, Nil).either.runNow must beLeft
    }
    "refuse to create a group (no writable tenant)" in {
      given cc: ChangeContext = zoneAro.newCC()
      val group = newGroup("group-created-by-readonly", None)
      woGroupRepo.create(group, rootCat).either.runNow must beLeft
    }
  }

  // read-time filtering on the other read APIs (filtering depends only on the access grant,
  // not on the plugin status, so these are independent of the tenant feature being enabled)
  "[Groups] Reading groups" should {
    "have admin (tenant=*) see the zoneA group in getAll" in {
      given qc: QueryContext = QueryContext.systemQC
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beTrue
    }
    "have a zoneA user see the zoneA group in getAll" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beTrue
    }
    "have a zoneB user NOT see the zoneA group in getAll" in {
      given qc: QueryContext = zoneB
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beFalse
    }
    "have a zoneA user see the zoneA group as a single read (getNodeGroupOpt)" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow.map(_._1.id) must beSome(groupWithTenantId)
    }
    "have a zoneB user NOT see the zoneA group as a single read (getNodeGroupOpt)" in {
      given qc: QueryContext = zoneB
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow must beNone
    }
    "have a zoneA user see the zoneA group in getAllNodeIds" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getAllNodeIds().runNow.keySet.contains(groupWithTenantId) must beTrue
    }
    "have a zoneB user NOT see the zoneA group in getAllNodeIds" in {
      given qc: QueryContext = zoneB
      roGroupRepo.getAllNodeIds().runNow.keySet.contains(groupWithTenantId) must beFalse
    }
    "have a zoneB user NOT see the zoneA group in findGroupWithAnyMember" in {
      given qc: QueryContext = zoneB
      // the zoneA group's members, if any, must not leak to a zoneB user
      val membersOfZoneA =
        roGroupRepo.getNodeGroupOpt(groupWithTenantId)(using QueryContext.systemQC).runNow.map(_._1.serverList).getOrElse(Set())
      roGroupRepo.findGroupWithAnyMember(membersOfZoneA.toSeq).runNow.contains(groupWithTenantId) must beFalse
    }
  }

  // write operations on a group must be refused for a user that can't see it, whatever the plugin status
  "[Groups] Writing a group a user can't see" should {
    "refuse to delete it" in {
      given cc: ChangeContext = zoneB.newCC()
      woGroupRepo.delete(groupWithTenantId).either.runNow must beLeft
    }
    "refuse to move it" in {
      given cc: ChangeContext = zoneB.newCC()
      woGroupRepo.move(groupWithTenantId, rootCat).either.runNow must beLeft
    }
    "refuse to update its node list" in {
      given cc: ChangeContext = zoneB.newCC()
      woGroupRepo.updateDiffNodes(groupWithTenantId, Nil, Nil).either.runNow must beLeft
    }
    "still be visible to admin afterwards (it was not modified)" in {
      given qc: QueryContext = QueryContext.systemQC
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow.map(_._1.id) must beSome(groupWithTenantId)
    }
  }

  // a `r` (read-only) tenant access grants read but not write on that tenant's objects
  "[Groups] A read-only (r) tenant access" should {
    "allow to read the tenant's group (getNodeGroupOpt)" in {
      given qc: QueryContext = zoneAro
      roGroupRepo.getNodeGroupOpt(groupWithTenantId).runNow.map(_._1.id) must beSome(groupWithTenantId)
    }
    "allow to read the tenant's group (getAll)" in {
      given qc: QueryContext = zoneAro
      roGroupRepo.getAll().runNow.map(_.id).contains(groupWithTenantId) must beTrue
    }
    "refuse to delete the tenant's group" in {
      given cc: ChangeContext = zoneAro.newCC()
      woGroupRepo.delete(groupWithTenantId).either.runNow must beLeft
    }
    "refuse to move the tenant's group" in {
      given cc: ChangeContext = zoneAro.newCC()
      woGroupRepo.move(groupWithTenantId, rootCat).either.runNow must beLeft
    }
    "refuse to update the tenant's group node list" in {
      given cc: ChangeContext = zoneAro.newCC()
      woGroupRepo.updateDiffNodes(groupWithTenantId, Nil, Nil).either.runNow must beLeft
    }
    "refuse to create a group (no writable tenant)" in {
      given cc: ChangeContext = zoneAro.newCC()
      val group = newGroup("group-created-by-readonly", None)
      woGroupRepo.create(group, rootCat).either.runNow must beLeft
    }
  }

  def newGroup(id: String, tenant: Option[SecurityTag]): NodeGroup =
    NodeGroup(NodeGroupId(NodeGroupUid(id)), id, id, Nil, None, serverList = Set(), _isEnabled = true, security = tenant)

  "[Groups] Creating a group" should {
    "put no security tag if it's a Grant '*', even if plugin disabled" in {
      given cc: ChangeContext = ChangeContext.newForRudder()
      given qc: QueryContext  = cc.toQC

      val group = newGroup("grantAll-feature-disabled", None)
      (woGroupRepo.create(group, rootCat) *> roGroupRepo.getNodeGroup(group.id)).runNow._1.security must beNone
    }
    "lead to an error if the user has a tenant and the plugin is disabled" in {
      given cc: ChangeContext = zoneA.newCC()
      given qc: QueryContext  = cc.toQC

      val group = newGroup("grantZoneA-feature-disabled", None)
      (woGroupRepo.create(group, rootCat) *> roGroupRepo.getNodeGroup(group.id)).either.runNow.left
        .map(_.msg) must beLeft(
        beEqualTo("Object 'grantZoneA-feature-disabled' [*] can't be modified by 'zoneA user' (perm:tags:[zoneA])")
      )
    }
    "automatically get the correct tenant when the plugin is enabled" in {
      given cc: ChangeContext = zoneA.newCC()

      val group = newGroup("grantZoneA-feature-enabled", None)
      (tenantRepo.setTenantEnabled(true) *> woGroupRepo.create(group, rootCat) *> roGroupRepo.getNodeGroup(group.id)(using
        cc.toQC
      )).runNow._1.security must beEqualTo(zoneA.accessGrant.toSecurityTag)
    }
  }
  // A system object is admin-only to change, uniformly, *in addition to* tenant scoping: even a tenant
  // user who can see and (tenant-wise) write a system object must be refused, because system objects are
  // shared/global and a change can affect other tenants.
  "[Groups] The system-object admin-only guard" should {
    val sysGroupId = NodeGroupId(NodeGroupUid("system-zoneA-group"))
    def sysGroup(desc: String): NodeGroup = {
      NodeGroup(
        sysGroupId,
        "system-zoneA-group",
        desc,
        Nil,
        None,
        isDynamic = false,
        serverList = Set(),
        _isEnabled = true,
        isSystem = true,
        security = Some(SecurityTag.ByTenants(Chunk(TenantId("zoneA"))))
      )
    }

    "let an admin (grant '*') create a system group tagged with a tenant" in {
      given cc: ChangeContext = ChangeContext.newForRudder()
      (tenantRepo.setTenantEnabled(true) *> woGroupRepo.create(sysGroup("v1"), rootCat)).either.runNow must beRight
    }
    "confirm the zoneA user can actually see that system group (so the block below is the system guard, not tenant scoping)" in {
      given qc: QueryContext = zoneA
      roGroupRepo.getNodeGroupOpt(sysGroupId).runNow.map(_._1.id) must beSome(sysGroupId)
    }
    "refuse a tenant user (who can see it) from updating that system group" in {
      given cc: ChangeContext = zoneA.newCC()
      woGroupRepo.updateSystemGroup(sysGroup("v2-by-zoneA")).either.runNow must beLeft
    }
    "refuse a tenant user from deleting that system group" in {
      given cc: ChangeContext = zoneA.newCC()
      woGroupRepo.delete(sysGroupId).either.runNow must beLeft
    }
    "still let an admin update that system group" in {
      given cc: ChangeContext = ChangeContext.newForRudder()
      woGroupRepo.updateSystemGroup(sysGroup("v3-by-admin")).either.runNow must beRight
    }
  }

  "[Groups] Updating a group" should {
    "doesn't change the tag if the plugin is disabled" in {
      given cc: ChangeContext = ChangeContext.newForRudder()
      given qc: QueryContext  = cc.toQC

      val res = for {
        _ <- tenantRepo.setTenantEnabled(false)
        g <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
        h  = g.copy(security = None)
        _ <- woGroupRepo.update(h)
        i <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
      } yield i.security

      res.runNow must beEqualTo(zoneA.accessGrant.toSecurityTag)
    }

    "lead to an error if the user has a tenant and the plugin is disabled" in {
      given cc: ChangeContext = zoneA.newCC()
      val group = newGroup(groupWithTenantId.uid.value, None)
      woGroupRepo
        .update(group)
        .either
        .runNow
        .left
        .map(_.msg) must beLeft(
        beEqualTo("Object 'test-group-node1' [*] can't be modified by 'zoneA user' (perm:tags:[zoneA])")
      )
    }

    // only admin can update the tenant list: a non-admin user's tenant change is ignored and the
    // existing tenants are kept (this runs while groupWithTenantId is still in zoneA).
    "ignore a non-admin user's attempt to change the tenant list (keep existing tenants)" in {
      given cc: ChangeContext = zoneABC.newCC()
      given qc: QueryContext  = cc.toQC

      // groupWithTenantId is in zoneA
      val res = for {
        _ <- tenantRepo.setTenantEnabled(true)
        g <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
        h  = g.copy(security = zoneB.accessGrant.toSecurityTag)
        _ <- woGroupRepo.update(h)
        i <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
      } yield i.security

      res.runNow must beEqualTo(zoneA.accessGrant.toSecurityTag)
    }

    // an admin can GROW the tenant list (add a tenant), because visibility is only allowed to increase
    // (monotonic-growth law). Here zoneA -> zoneA + zoneB.
    "allow an admin (grant '*') to grow the tenant list" in {
      given cc: ChangeContext = ChangeContext.newForRudder()
      given qc: QueryContext  = cc.toQC

      val zoneAB = Some(SecurityTag.ByTenants(Chunk(TenantId("zoneA"), TenantId("zoneB"))))
      // groupWithTenantId is in zoneA
      val res    = for {
        _ <- tenantRepo.setTenantEnabled(true)
        g <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
        h  = g.copy(security = zoneAB)
        _ <- woGroupRepo.update(h)
        i <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
      } yield i.security

      res.runNow must beEqualTo(zoneAB)
    }

    // even an admin can NOT narrow the tenant list (drop a tenant): visibility can only grow.
    // groupWithTenantId is now zoneA + zoneB (from the growth test above).
    "refuse even an admin narrowing the tenant list (drop a tenant)" in {
      given cc: ChangeContext = ChangeContext.newForRudder()
      given qc: QueryContext  = cc.toQC

      val res = for {
        _ <- tenantRepo.setTenantEnabled(true)
        g <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
        h  = g.copy(security = zoneA.accessGrant.toSecurityTag) // drop zoneB
        _ <- woGroupRepo.update(h)
      } yield ()

      res.either.runNow.left.map(_.msg) must beLeft(
        beEqualTo(
          "Security tag of object 'test-group-node1' can not change from '[zoneA,zoneB]' to '[zoneA]': " +
          "visibility can only grow (add tenants, or open the object), never shrink. " +
          "To narrow the scope, create a new object with the wanted tenant list"
        )
      )
    }
  }
  // only admin can change the tenant list, so the "tenant does not exist" check is for an admin.
  // The added tenant must exist; growing zoneA+zoneB -> zoneA+zoneB+zoneC fails because zoneC is unknown.
  "get an error if an admin grows to a destination tenant ID that does not exist" in {
    given cc: ChangeContext = ChangeContext.newForRudder()
    given qc: QueryContext  = cc.toQC

    val zoneABC = Some(SecurityTag.ByTenants(Chunk(TenantId("zoneA"), TenantId("zoneB"), TenantId("zoneC"))))
    val res     = for {
      _ <- tenantRepo.setTenantEnabled(true)
      g <- roGroupRepo.getNodeGroup(groupWithTenantId).map(_._1)
      h  = g.copy(security = zoneABC)
      _ <- woGroupRepo.update(h)
    } yield ()

    res.either.runNow.left.map(_.msg) must beLeft(
      beEqualTo(
        "Object 'test-group-node1' security tag can not be updated to '[zoneA,zoneB,zoneC]' because tenant(s) 'zoneC' don't exist"
      )
    )
  }

  // in the test technique library, the active technique `user_defined_tech1` and its directive
  // `ce8aec6f-...` (and the parent category `ncf_techniques`) are tagged with tenant `zoneA`.
  val directiveWithTenantA = DirectiveUid("ce8aec6f-d371-4047-96d1-6b69ccdef9ae")
  val atRootCat            = ROOT_ACTIVE_TECHNIQUES

  "[Directives] Reading the full directive library" should {
    "let an admin (tenant=*) see the zoneA active technique and directive" in {
      given qc: QueryContext = QueryContext.systemQC
      val lib = roDirectiveRepo.getFullDirectiveLibrary().runNow
      (lib.allActiveTechniques.keySet.map(_.value).contains("user_defined_tech1") must beTrue) and
      (lib.allDirectives.keySet.map(_.uid.value).contains(directiveWithTenantA.value) must beTrue)
    }
    "let a zoneA user see the zoneA active technique and directive" in {
      given qc: QueryContext = zoneA
      val lib = roDirectiveRepo.getFullDirectiveLibrary().runNow
      (lib.allActiveTechniques.keySet.map(_.value).contains("user_defined_tech1") must beTrue) and
      (lib.allDirectives.keySet.map(_.uid.value).contains(directiveWithTenantA.value) must beTrue)
    }
    "hide the zoneA active technique and directive from a zoneB user" in {
      given qc: QueryContext = zoneB
      val lib = roDirectiveRepo.getFullDirectiveLibrary().runNow
      (lib.allActiveTechniques.keySet.map(_.value).contains("user_defined_tech1") must beFalse) and
      (lib.allDirectives.keySet.map(_.uid.value).contains(directiveWithTenantA.value) must beFalse)
    }
  }

  // An active technique created outside any tenant context (migration from 9.1, shared library initialization,
  // a new technique version, archive import) carries no tag and so it is admin-grant only.
  // A directive of a tenant that would end up under such an active technique is then not visible to that tenant
  // either: the library tree is pruned at the active technique level. That is the current, deliberate
  // behaviour and these tests pin it, so that the day the shared library is made visible to tenants, the
  // change is a conscious one.
  val directiveUnderUntaggedAt = DirectiveUid("directive-zoneA-untagged-at")

  "[Directives] A zoneA directive under an UNTAGGED active technique" should {
    "be visible to an admin" in {
      given qc: QueryContext = QueryContext.systemQC
      val lib = roDirectiveRepo.getFullDirectiveLibrary().runNow
      lib.allDirectives.keySet.map(_.uid.value).contains(directiveUnderUntaggedAt.value) must beTrue
    }
    "be hidden from the zoneB user it does not belong to" in {
      given qc: QueryContext = zoneB
      val lib = roDirectiveRepo.getFullDirectiveLibrary().runNow
      lib.allDirectives.keySet.map(_.uid.value).contains(directiveUnderUntaggedAt.value) must beFalse
    }
    "be hidden from a single read by that same zoneB user" in {
      given qc: QueryContext = zoneB
      roDirectiveRepo.getDirective(directiveUnderUntaggedAt).runNow must beNone
    }
    // this one documents the consequence of the untagged active technique: even its owner does not see it
    // in the library, because the tree is pruned at the active technique level
    "not even be visible to its own zoneA owner, as long as the active technique carries no tag" in {
      given qc: QueryContext = zoneA
      val lib = roDirectiveRepo.getFullDirectiveLibrary().runNow
      lib.allDirectives.keySet.map(_.uid.value).contains(directiveUnderUntaggedAt.value) must beFalse
    }
  }

  "[ActiveTechniques] Creating an active technique" should {
    // the tag `manageCreate` computes must actually reach LDAP
    "get the tenant of the user creating it" in {
      given cc: ChangeContext = zoneA.newCC()
      val name = TechniqueName("technique-created-by-zoneA")
      (tenantRepo.setTenantEnabled(true) *>
      woDirectiveRepo.addTechniqueInUserLibrary(atRootCat, name, Nil, PolicyTypes.rudderBase, None) *>
      roDirectiveRepo.getActiveTechnique(name)(using QueryContext.systemQC)).runNow
        .flatMap(_.security) must beEqualTo(zoneA.accessGrant.toSecurityTag)
    }
    "and be visible to that user, and only to them" in {
      val name = TechniqueName("technique-created-by-zoneA")
      (roDirectiveRepo.getActiveTechnique(name)(using zoneA).runNow must beSome) and
      (roDirectiveRepo.getActiveTechnique(name)(using zoneB).runNow must beNone)
    }
  }

  "[Directives] Reading a single directive" should {
    "be visible to a zoneA user" in {
      given qc: QueryContext = zoneA
      roDirectiveRepo.getDirective(directiveWithTenantA).runNow.map(_.id.uid.value) must beSome(directiveWithTenantA.value)
    }
    "be hidden from a zoneB user" in {
      given qc: QueryContext = zoneB
      roDirectiveRepo.getDirective(directiveWithTenantA).runNow must beNone
    }
  }

  "[Directives] Deleting a directive" should {
    "be refused for a user who can not see it" in {
      given cc: ChangeContext = zoneB.newCC()
      woDirectiveRepo.delete(directiveWithTenantA).either.runNow.left.map(_.msg) must beLeft(
        beEqualTo(s"Object '${directiveWithTenantA.value}' can't be deleted by zoneB user")
      )
    }
  }

  def newActiveTechniqueCategory(id: String, tenant: Option[SecurityTag]): ActiveTechniqueCategory =
    ActiveTechniqueCategory(ActiveTechniqueCategoryId(id), id, id, Nil, Nil, isSystem = false, security = tenant)

  "[ActiveTechniqueCategories] Creating a category" should {
    "lead to an error if the user has a tenant and the plugin is disabled" in {
      given cc: ChangeContext = zoneA.newCC()
      val cat = newActiveTechniqueCategory("cat-zoneA-feature-disabled", None)
      (tenantRepo.setTenantEnabled(false) *> woDirectiveRepo.addActiveTechniqueCategory(cat, atRootCat)).either.runNow.left
        .map(_.msg) must beLeft(
        beEqualTo("Object 'cat-zoneA-feature-disabled' [*] can't be modified by 'zoneA user' (perm:tags:[zoneA])")
      )
    }
    "automatically get the correct tenant when the plugin is enabled" in {
      given cc: ChangeContext = zoneA.newCC()
      val cat = newActiveTechniqueCategory("cat-zoneA-feature-enabled", None)
      (tenantRepo.setTenantEnabled(true) *>
      woDirectiveRepo.addActiveTechniqueCategory(cat, atRootCat) *>
      roDirectiveRepo.getActiveTechniqueCategory(cat.id)(using QueryContext.systemQC)).runNow
        .flatMap(_.security) must beEqualTo(zoneA.accessGrant.toSecurityTag)
    }
  }

  // in the test data, the rule `34323555-...` is tagged with tenant `zoneA`.
  val ruleWithTenantA = RuleId(RuleUid("34323555-6b6b-4d07-b3bd-043df1239797"))

  "[Rules] Reading all rules" should {
    "let an admin (tenant=*) see the zoneA rule" in {
      given qc: QueryContext = QueryContext.systemQC
      roRuleRepo.getAll().runNow.map(_.id.serialize).contains(ruleWithTenantA.serialize) must beTrue
    }
    "let a zoneA user see the zoneA rule" in {
      given qc: QueryContext = zoneA
      roRuleRepo.getAll().runNow.map(_.id.serialize).contains(ruleWithTenantA.serialize) must beTrue
    }
    "hide the zoneA rule from a zoneB user" in {
      given qc: QueryContext = zoneB
      roRuleRepo.getAll().runNow.map(_.id.serialize).contains(ruleWithTenantA.serialize) must beFalse
    }
  }

  "[Rules] Reading a single rule" should {
    "be visible to a zoneA user" in {
      given qc: QueryContext = zoneA
      roRuleRepo.getOpt(ruleWithTenantA).runNow.map(_.id.serialize) must beSome(ruleWithTenantA.serialize)
    }
    "be hidden from a zoneB user" in {
      given qc: QueryContext = zoneB
      roRuleRepo.getOpt(ruleWithTenantA).runNow must beNone
    }
  }

  "[Rules] Deleting a rule" should {
    "be refused for a user who can not see it" in {
      given cc: ChangeContext = zoneB.newCC()
      woRuleRepo.delete(ruleWithTenantA).either.runNow.left.map(_.msg) must beLeft(
        beEqualTo(s"Object '${ruleWithTenantA.serialize}' can't be deleted by zoneB user")
      )
    }
  }

  def newRule(id: String, tenant: Option[SecurityTag]): Rule =
    Rule(RuleId(RuleUid(id)), id, Constants.ROOT_RULE_CATEGORY, security = tenant)

  "[Rules] Creating a rule" should {
    "lead to an error if the user has a tenant and the plugin is disabled" in {
      given cc: ChangeContext = zoneA.newCC()
      val rule = newRule("rule-zoneA-feature-disabled", None)
      (tenantRepo.setTenantEnabled(false) *> woRuleRepo.create(rule)).either.runNow.left.map(_.msg) must beLeft(
        beEqualTo("Object 'rule-zoneA-feature-disabled' [*] can't be modified by 'zoneA user' (perm:tags:[zoneA])")
      )
    }
    "automatically get the correct tenant when the plugin is enabled" in {
      given cc: ChangeContext = zoneA.newCC()
      val rule = newRule("rule-zoneA-feature-enabled", None)
      (tenantRepo.setTenantEnabled(true) *> woRuleRepo.create(rule) *>
      roRuleRepo.getOpt(rule.id)(using QueryContext.systemQC)).runNow
        .flatMap(_.security) must beEqualTo(zoneA.accessGrant.toSecurityTag)
    }
  }

  // in the test data, the global parameter `param-zoneA` is tagged with tenant `zoneA`.
  val parameterWithTenantA = "param-zoneA"

  "[Parameters] Reading all parameters" should {
    "let an admin (tenant=*) see the zoneA parameter" in {
      given qc: QueryContext = QueryContext.systemQC
      roGlobalPropertyRepo.getAllGlobalParameters().runNow.map(_.name).contains(parameterWithTenantA) must beTrue
    }
    "let a zoneA user see the zoneA parameter" in {
      given qc: QueryContext = zoneA
      roGlobalPropertyRepo.getAllGlobalParameters().runNow.map(_.name).contains(parameterWithTenantA) must beTrue
    }
    "hide the zoneA parameter from a zoneB user" in {
      given qc: QueryContext = zoneB
      roGlobalPropertyRepo.getAllGlobalParameters().runNow.map(_.name).contains(parameterWithTenantA) must beFalse
    }
  }

  "[Parameters] Reading a single parameter" should {
    "be visible to a zoneA user" in {
      given qc: QueryContext = zoneA
      roGlobalPropertyRepo.getGlobalParameter(parameterWithTenantA).runNow.map(_.name) must beSome(parameterWithTenantA)
    }
    "be hidden from a zoneB user" in {
      given qc: QueryContext = zoneB
      roGlobalPropertyRepo.getGlobalParameter(parameterWithTenantA).runNow must beNone
    }
  }

  "[Parameters] Deleting a parameter" should {
    "be refused for a user who can not see it" in {
      given cc: ChangeContext = zoneB.newCC()
      woGlobalPropertyRepo.delete(parameterWithTenantA, None).either.runNow.left.map(_.msg) must beLeft(
        beEqualTo(s"Object '$parameterWithTenantA' can't be deleted by zoneB user")
      )
    }
  }

  def newParameter(name: String, tenant: Option[SecurityTag]): GlobalParameter = {
    GlobalParameter
      .parse(name, GitVersion.DEFAULT_REV, "\"" + name + "\"", None, "", None, Visibility.default, tenant)
      .getOrElse(throw new RuntimeException(s"Error in test: can not build parameter '$name'"))
  }

  "[Parameters] Creating a parameter" should {
    "lead to an error if the user has a tenant and the plugin is disabled" in {
      given cc: ChangeContext = zoneA.newCC()
      val param = newParameter("param-zoneA-feature-disabled", None)
      (tenantRepo.setTenantEnabled(false) *> woGlobalPropertyRepo.saveParameter(param)).either.runNow.left
        .map(_.msg) must beLeft(
        beEqualTo("Object 'param-zoneA-feature-disabled' [*] can't be modified by 'zoneA user' (perm:tags:[zoneA])")
      )
    }
    "automatically get the correct tenant when the plugin is enabled" in {
      given cc: ChangeContext = zoneA.newCC()
      val param = newParameter("param-zoneA-feature-enabled", None)
      (tenantRepo.setTenantEnabled(true) *> woGlobalPropertyRepo.saveParameter(param) *>
      roGlobalPropertyRepo.getGlobalParameter(param.name)(using QueryContext.systemQC)).runNow
        .flatMap(_.security) must beEqualTo(zoneA.accessGrant.toSecurityTag)
    }
  }
}
