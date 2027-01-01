/*
 *************************************************************************************
 * Copyright 2023 Normation SAS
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

package com.normation.rudder.rest

import com.normation.JsonSpecMatcher
import com.normation.rudder.AuthorizationType
import com.normation.rudder.Rights
import com.normation.rudder.api.ApiAuthorization
import com.normation.rudder.rest.RudderJsonResponse.LiftJsonResponse
import com.normation.rudder.rest.internal.JStatusResponse
import com.normation.rudder.rest.internal.SharedFilesAPI
import com.normation.rudder.tenants.TenantAccessGrant
import com.normation.rudder.users.AuthenticatedUser
import com.normation.rudder.users.RudderAccount
import com.normation.rudder.users.UserPassword
import com.normation.rudder.users.UserService
import net.liftweb.common.Box
import net.liftweb.common.Full
import net.liftweb.http.LiftResponse
import net.liftweb.http.LiftRules
import org.junit.runner.*
import org.specs2.mutable.*
import org.specs2.runner.*
import scala.annotation.nowarn
import zio.json.*

@RunWith(classOf[JUnitRunner])
@nowarn
class SharedFilesApiTest extends Specification with JsonSpecMatcher {

  val restTestSetUp = RestTestSetUp.newEnv
  val restTest      = new RestTest(restTestSetUp.liftRules)

  "Testing resourceExplorer" >> {
    "uploading file" in {
      restTest.testBinaryPOSTResponse(
        "/secure/api/resourceExplorer/draft/09533e85-37ae-431e-b9bb-87666aeecf6b/1.0",
        "file",
        "test-file.txt",
        "test upload shared file content".getBytes("UTF-8"),
        Map("destination" -> "/")
      ) {
        // This is still the old Lift Json response, migrate to JsonRudderApiResponse after migrating SharedFilesAPI to zio-json
        case Full(jsonResponse: LiftJsonResponse[JStatusResponse]) =>
          jsonResponse.code must beEqualTo(200)
          jsonResponse.json.toJson must equalsJsonSemantic("""
                                                             |{
                                                             |  "success":true,
                                                             |  "error":null
                                                             |}
                                                             |""".stripMargin)

        case err => ko(s"I got an error in test: ${err}")
      }
    }

    "uploading file which is too big" in {
      val fileContent: Array[Byte] = new Array(SharedFilesAPI.MAX_FILE_SIZE + 1)
      // Fill with random bytes
      // scala.util.Random.nextBytes(fileContent)

      restTest.testBinaryPOSTResponse(
        "/secure/api/resourceExplorer/draft/09533e85-37ae-431e-b9bb-87666aeecf6b/1.0",
        "file",
        "test-file.txt",
        fileContent,
        Map("destination" -> "/")
      ) {
        // This is still the old Lift Json response, migrate to JsonRudderApiResponse after migrating SharedFilesAPI to zio-json
        case Full(jsonResponse: LiftJsonResponse[JStatusResponse]) =>
          jsonResponse.code must beEqualTo(413)
          val maxSize = restTestSetUp.liftRules.maxMimeSize / 1024 / 1024
          jsonResponse.json.toJson must equalsJsonSemantic(s"""
                                                              |{
                                                              |  "success":false,
                                                              |  "error":"File exceeds the maximum upload size of ${maxSize}MB"
                                                              |}
                                                              |""".stripMargin)

        case err => ko(s"I got an error in test: ${err}")
      }
    }

    "reject path traversal in the technique path" in {
      val repo = restTestSetUp.mockGitRepo.configurationRepositoryRoot

      def mustBeRejected(url: String) = {
        restTest.testBinaryPOSTResponse(
          s"/secure/api/resourceExplorer/${url}",
          "file",
          "test-file.txt",
          "content".getBytes("UTF-8"),
          Map("destination" -> "/")
        ) {
          case Full(jsonResponse: LiftJsonResponse[JStatusResponse]) =>
            (jsonResponse.code must beEqualTo(403)) and
            ((repo / "traversal").exists must beFalse) and
            ((repo / "techniques" / "traversal").exists must beFalse)

          case err => ko(s"I got an error in test: ${err}")
        }
      }

      "in draft id" in mustBeRejected("draft/../traversal")
      "in technique category" in mustBeRejected("traversal/1.0/..")
      "in root category" in mustBeRejected("traversal/1.0")
    }

    "not create directories when they are not needed" in {
      val repo = restTestSetUp.mockGitRepo.configurationRepositoryRoot

      def restTestWithRights(rights: AuthorizationType*): RestTest = {
        val user        = new AuthenticatedUser {
          override val account:     RudderAccount     = RudderAccount.User("limited-user", UserPassword.unsafeHashed("pass"))
          override val authz:       Rights            = Rights.NoRights
          override val apiAuthz:    ApiAuthorization  = ApiAuthorization.None
          override val accessGrant: TenantAccessGrant = TenantAccessGrant.All
          override def actorIp:     Option[String]    = None
          override def checkRights(auth: AuthorizationType): Boolean = rights.contains(auth)
        }
        val userService = new UserService { override def getCurrentUser: Option[AuthenticatedUser] = Some(user) }
        val rules       = new LiftRules()
        rules.statelessDispatch.append(new SharedFilesAPI(userService, "unknown-shared-folder-path", repo.pathAsString))
        new RestTest(rules)
      }

      def get(rest: RestTest, id: String, code: Int) = {
        rest.testGETResponse(s"/secure/api/resourceExplorer/${id}/1.0/ncf_techniques?action=download&path=/file.txt")(
          check(id, code)
        )
      }

      def list(rest: RestTest, id: String, code: Int) = {
        rest.testPOSTResponse(s"/secure/api/resourceExplorer/${id}/1.0/ncf_techniques", """{"action":"list","path":"/"}""")(
          check(id, code)
        )
      }

      def check(id: String, code: Int)(response: Box[LiftResponse]) = {
        (response.map(_.toResponse.code) must beEqualTo(Full(code))) and
        ((repo / "techniques" / "ncf_techniques" / id).exists must beFalse)
      }

      "on read without rights" in get(restTestWithRights(), "authz1", 403)
      "on write without rights" in list(restTestWithRights(), "authz2", 403)
      "on write with only read rights" in list(restTestWithRights(AuthorizationType.Configuration.Read), "authz3", 403)
      "on read with read rights" in get(restTestWithRights(AuthorizationType.Configuration.Read), "authz4", 500)
    }

    "create the resources directory on write with write rights" in {
      restTest.testPOSTResponse(
        "/secure/api/resourceExplorer/draft/authz5/1.0",
        """{"action":"list","path":"/"}"""
      )(_.map(_.toResponse.code) must beEqualTo(Full(200)))
    }
  }

}
