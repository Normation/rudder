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

package com.normation.cfclerk.domain

import better.files.File
import com.normation.errors.*
import org.junit.runner.RunWith
import zio.*
import zio.test.*
import zio.test.Assertion.*
import zio.test.junit.ZTestJUnitRunner

/*
 * Going out of the `resources` directory is tested in `DeleteTechniqueResourceTest`, where the
 * directory is fixed so that the error message, which contains its real path, can be hardcoded.
 */
@RunWith(classOf[ZTestJUnitRunner])
class ResourceNameTest extends ZIOSpecDefault {

  override def spec: Spec[TestEnvironment & Scope, Any] = {
    suite("ResourceName.sanitize")(
      test("normalizes the name, relative to the resources directory") {
        for {
          dir   <- resourcesDir
          names <- ZIO.foreach(
                     List(
                       ResourceName("files/my_resource.txt"),
                       ResourceName("files/./my_resource.txt"),
                       ResourceName("files//my_resource.txt"),
                       ResourceName("files/../files/my_resource.txt"),
                       ResourceName("/files/my_resource.txt")
                     )
                   )(ResourceName.sanitize(dir, _))
        } yield {
          assertTrue(names == List.fill(5)(ResourceName("files/my_resource.txt")))
        }
      },
      test("rejects a name designating the resources directory itself") {
        for {
          dir   <- resourcesDir
          empty <- ResourceName.sanitize(dir, ResourceName("")).exit
          dot   <- ResourceName.sanitize(dir, ResourceName(".")).exit
          up    <- ResourceName.sanitize(dir, ResourceName("files/..")).exit
        } yield {
          assert(empty)(fails(hasMessage("Resource name '' does not designate a file of the technique"))) &&
          assert(dot)(fails(hasMessage("Resource name '.' does not designate a file of the technique"))) &&
          assert(up)(fails(hasMessage("Resource name 'files/..' does not designate a file of the technique")))
        }
      },
      test("rejects a name which is not a valid path") {
        for {
          dir    <- resourcesDir
          result <- ResourceName.sanitize(dir, ResourceName("a\u0000b")).exit
        } yield {
          assert(result)(fails(isSubtype[SystemError](hasMessage("Resource name 'a\u0000b' is not a valid path"))))
        }
      }
    )
  }

  // its location does not appear in the asserted results, so it can be a random temporary directory
  private val resourcesDir: ZIO[Scope, RudderError, File] = {
    ZIO.acquireRelease(IOResult.attempt {
      val dir = File.newTemporaryDirectory("rudder-test-resource-name-") / "resources"
      (dir / "files" / "my_resource.txt").createIfNotExists(createParents = true)
      dir
    })(dir => ZIO.succeed(dir.parent.delete(swallowIOExceptions = true)))
  }

  private def hasMessage(expected: String): Assertion[RudderError] =
    hasField("msg", (e: RudderError) => e.msg, equalTo(expected))
}
