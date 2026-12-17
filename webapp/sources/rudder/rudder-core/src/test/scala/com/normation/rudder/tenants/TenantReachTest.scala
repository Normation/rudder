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

package com.normation.rudder.tenants

import org.junit.runner.*
import org.specs2.mutable.*
import org.specs2.runner.*
import zio.Chunk

/*
 * Which tags an object reaches, given its own tag (rule to nodes, group to members, ADR 30394-group-members-and-tenants).
 */
@RunWith(classOf[JUnitRunner])
class TenantReachTest extends Specification {

  private def tenants(ids: String*): Option[SecurityTag] = Some(SecurityTag.ByTenants(Chunk.fromIterable(ids.map(TenantId(_)))))

  private val (a, b, ab) = (tenants("zoneA"), tenants("zoneB"), tenants("zoneA", "zoneB"))
  private val open       = Some(SecurityTag.OpenRo)

  "an object" should {
    "tagged with tenants reach the objects sharing one of them, and the open ones" in {
      val reach = TenantReach.of(a)
      (reach.reaches(a) must beTrue) and (reach.reaches(ab) must beTrue) and (reach.reaches(open) must beTrue) and
      (reach.reaches(b) must beFalse) and (reach.reaches(None) must beFalse)
    }
    "without tag or open reach every object" in {
      val tags = List(a, b, ab, None)
      (tags.map(t => TenantReach.of(None).reaches(t)) must contain(beTrue).forall) and
      (tags.map(t => TenantReach.of(open).reaches(t)) must contain(beTrue).forall)
    }
    "tagged with no tenant reach nothing but the open objects" in {
      val reach = TenantReach.of(tenants())
      (List(a, b, None).map(t => reach.reaches(t)) must contain(beFalse).forall) and (reach.reaches(open) must beTrue)
    }
  }
}
