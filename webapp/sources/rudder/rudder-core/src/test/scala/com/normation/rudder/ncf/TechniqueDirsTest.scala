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

package com.normation.rudder.ncf

import better.files.File
import com.normation.errors.*
import com.normation.inventory.domain.Version
import com.normation.rudder.ncf.TechniqueDirs.*
import com.normation.zio.*
import org.junit.runner.RunWith
import org.specs2.mutable.Specification
import org.specs2.runner.JUnitRunner

@RunWith(classOf[JUnitRunner])
class TechniqueDirsTest extends Specification {

  // directories don't need to exist
  private val repo = File("/rudder-test-missing-dir/configuration-repository")
  private val id   = BundleName("foo")
  private val v1   = Version("1.0")

  private def path(dir: IOResult[File]): String = repo.relativize(dir.runNow).toString

  "directories follow the layout of the configuration repository" >> {
    (path(repo.techniqueDir("ncf_techniques/web", id, v1)) must beEqualTo("techniques/ncf_techniques/web/foo/1.0")) and
    (path(repo.techniqueResourcesDir("ncf_techniques", id, v1)) must beEqualTo("techniques/ncf_techniques/foo/1.0/resources")) and
    (path(repo.draftDir("draft1", v1)) must beEqualTo("workspace/draft1/1.0")) and
    (path(repo.draftResourcesDir("draft1", v1)) must beEqualTo("workspace/draft1/1.0/resources"))
  }

  "extra / in the category are ignored" >> {
    path(repo.techniqueDir("/ncf_techniques//web/", id, v1)) must beEqualTo("techniques/ncf_techniques/web/foo/1.0")
  }

  "the root category and path traversal are refused" >> {
    List(
      repo.techniqueDir("", id, v1),
      repo.techniqueDir("/", id, v1),
      repo.techniqueDir("../shared-files", id, v1),
      repo.techniqueDir("ncf_techniques", BundleName("../foo"), v1),
      repo.techniqueDir("ncf_techniques", BundleName(""), v1),
      repo.techniqueResourcesDir("ncf_techniques", id, Version("..")),
      repo.draftDir("../techniques", v1),
      repo.draftResourcesDir("", v1)
    ).map(_.either.runNow must beLeft(beAnInstanceOf[SecurityError])).reduce(_ and _)
  }
}
