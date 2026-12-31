/*
 *************************************************************************************
 * Copyright 2011 Normation SAS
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

package com.normation.inventory.domain

import com.normation.errors.Inconsistency
import com.normation.errors.IOResult
import java.security.MessageDigest
import java.util.Locale
import scala.util.matching.Regex
import zio.json.JsonCodec
import zio.syntax.ToZio

trait Uuid extends Any {
  def value: String
}

// TODO: migration-scala3 - bug: https://github.com/lampepfl/dotty/issues/16467
final case class NodeId(val value: String) extends AnyVal with Uuid

object NodeId {
  given JsonCodec[NodeId] = JsonCodec.string.transform(NodeId.apply, _.value)

  extension (self: NodeId) {
    // the same for all the ID that LDAP does not distinguish
    def ldapKey: String = self.value.toLowerCase(Locale.ROOT)

    // Agents, relayd and Apache compare node ID exactly, LDAP ignores case. So the ID keeps the case of its first
    // registration everywhere, and an ID that differs only by case from a known one is refused.
    def isCaseVariantOf(other: NodeId): Boolean = self.value != other.value && self.ldapKey == other.ldapKey
  }
}

final case class MachineUuid(val value: String) extends AnyVal with Uuid

final case class SoftwareUuid(val value: String) extends AnyVal with Uuid

object SoftwareUuid {
  val pattern: Regex = "softwareId=(.*),ou=Software,.*".r

  def SoftwareUuidFromDnString(dnString: String): IOResult[SoftwareUuid] = {
    dnString match {
      case pattern(uuid) => SoftwareUuid(uuid).succeed
      case _             => Inconsistency(s"String ${dnString} doesn't match the expected format for software").fail
    }
  }
}
final case class MotherBoardUuid(val value: String) extends AnyVal with Uuid

object IdGenerator {

  /**
   * Generate a (stable) UUID from a string (ie, given the same string, get the same UUID).
   * Use MD5, so expects the same collision rate than it.
   */
  def md5Hash(s: String): String = {
    val md5 = MessageDigest.getInstance("MD5").digest(s.getBytes)
    val id  = (md5.map(0xff & _).map("%02x".format(_)).foldLeft("")(_ + _)).toLowerCase
    s"${id.substring(0, 8)}-${id.substring(8, 12)}-${id.substring(12, 16)}-${id.substring(16, 20)}-${id.substring(20)}"
  }
}
