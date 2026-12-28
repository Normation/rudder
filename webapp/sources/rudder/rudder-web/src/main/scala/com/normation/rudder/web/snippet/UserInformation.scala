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

package com.normation.rudder.web.snippet

import bootstrap.liftweb.RudderConfig
import bootstrap.liftweb.UserLogout
import com.normation.plugins.DefaultExtendableSnippet
import com.normation.rudder.Role
import com.normation.rudder.domain.logger.ApplicationLogger
import com.normation.rudder.tenants.TenantAccessGrant
import com.normation.rudder.users.*
import com.normation.utils.DateFormaterService
import com.normation.utils.DateFormaterService.toJodaDateTime
import com.normation.zio.*
import net.liftweb.common.*
import net.liftweb.http.*
import net.liftweb.http.js.*
import net.liftweb.util.CssSel
import net.liftweb.util.Helpers.*
import org.springframework.security.core.context.SecurityContextHolder
import scala.xml.NodeSeq

class UserInformation extends DispatchSnippet with DefaultExtendableSnippet[UserInformation] {

  val userRepo = RudderConfig.userRepository

  override def mainDispatch: Map[String, NodeSeq => NodeSeq] = Map(
    "userCredentials" -> ((xml: NodeSeq) => userCredentials(xml)),
    "logout"          -> ((xml: NodeSeq) => logout(xml))
  )

  def userCredentials: CssSel = {
    CurrentUser.get match {
      case Some(u) =>
        val displayName = userRepo.get(u.getUsername).runNow match {
          case None       => u.getUsername
          case Some(info) => info.name.filter(_.strip.nonEmpty).getOrElse(info.id)
        }

        val roles = s"User roles: ${Role.toDisplayNames(u.roles).mkString(", ")}"

        /*
         * Tenants are listed when multi-tenants is enabled, or else it's not meaningful...
         * See https://issues.rudder.io/issues/29492
         */
        val tenants = if (RudderConfig.tenantService.tenantsEnabled) {
          val grant = u.accessGrant match {
            case TenantAccessGrant.All  => "all"
            case TenantAccessGrant.None => "none"
            case l: TenantAccessGrant.ByTenants => l.serialize
          }
          Some(s"User tenants: ${grant}")
        } else None

        val lastSession = userRepo.getLastPreviousLogin(u.getUsername).runNow match {
          case None    => ""
          case Some(s) =>
            s"Last login on '${DateFormaterService.getDisplayDate(s.creationDate.toJodaDateTime)}' with '${s.authMethod}' authentication"
        }

        val infos = List(roles) ++ tenants.toList ++ List(lastSession)
        "#openerAccount" #> <span id="openerAccount" title={infos.mkString("\n")}>{displayName}</span>

      case None =>
        S.session.foreach { session =>
          SecurityContextHolder.clearContext()
          session.destroySession()
        }
        "#user-menu *" #> <p class="error">Error when trying to fetch user details.</p>
    }
  }

  def logout: CssSel = {
    "*" #> SHtml.ajaxButton(
      "Log out",
      JE.Call("logout"),
      { () =>
        {
          val redirect = (S.session match {
            case Full(session) => // we have a session, try to know who is login out
              UserLogout.cleanUpSession(session, "User asked for logout")
            case e: EmptyBox => // no session ? Strange, but ok, nobody is login
              ApplicationLogger.debug("Logout called for a non existing session, nothing more done")
              None
          })
          JsCmds.RedirectTo(redirect.map(_.toString).getOrElse("/"))
        }
      },
      ("class", "btn btn-danger")
    )
  }

}
