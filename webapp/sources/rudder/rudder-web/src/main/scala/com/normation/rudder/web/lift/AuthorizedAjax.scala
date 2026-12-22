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

package com.normation.rudder.web.lift

import com.normation.rudder.ActionType
import com.normation.rudder.AuthorizationType
import com.normation.rudder.domain.logger.ApplicationLoggerPure
import com.normation.rudder.tenants.QueryContext
import com.normation.rudder.users.CurrentUser
import net.liftweb.http.js.JsCmd
import net.liftweb.http.js.JsCmds.Run
import scala.xml.NodeSeq

/*
 * Server-side right check for Lift ajax handlers.
 *
 * Spring lets every `/lift/` URL through (`permitAll` in applicationContext-security.xml), so a registered Lift
 * function runs for anybody who sends its id: the Scala code is the only authorization. `lift:authz` inside a
 * component template only removes markup after the enclosing snippet registered the function, so it is cosmetic.
 * Every handler that writes is built with `ifAllowed` or runs its action through `guard`.
 *
 * Callbacks run with the user of the page render: Lift restores the render-time RequestVars, `CurrentUser` included.
 * No current user means no right. `CurrentUser` is read on the Lift request thread, before `action` runs, never inside a
 * ZIO effect (see ADR 28452); the actor name comes from the caller's `QueryContext`.
 */
object AuthorizedAjax {

  // only write rights: a handler that reads needs no guard
  type WriteRight = AuthorizationType & ActionType.Write

  private val deniedMessage: String = "You are not authorized to perform that action"

  /*
   * Build `xml`, and so register the handlers it contains, only when the current user has `right`.
   */
  def ifAllowed(right: WriteRight)(xml: => NodeSeq): NodeSeq = {
    if (CurrentUser.checkRights(right)) xml else NodeSeq.Empty
  }

  /*
   * Run `action` when the current user has `right`, otherwise log the refusal and display an error notification.
   */
  def guard(right: WriteRight)(action: => JsCmd)(using qc: QueryContext): JsCmd = {
    guardWith(CurrentUser.checkRights, qc.actor.name)(right)(action)
  }

  private[lift] def guardWith(checkRights: AuthorizationType => Boolean, actor: String)(
      right: WriteRight
  )(action: => JsCmd): JsCmd = {
    if (checkRights(right)) action
    else {
      ApplicationLoggerPure.Auth.logEffect.warn(
        s"Ajax action refused to '${actor}': right '${right.id}' is missing"
      )
      Run(s"createErrorNotification(${JsCommands.inlineScriptString(deniedMessage)})")
    }
  }
}
