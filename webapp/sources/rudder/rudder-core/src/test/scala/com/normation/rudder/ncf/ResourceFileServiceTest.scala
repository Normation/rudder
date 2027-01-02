/*
 *************************************************************************************
 * Copyright 2024 Normation SAS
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

import com.normation.cfclerk.domain.TechniqueId
import com.normation.cfclerk.domain.TechniqueName
import com.normation.cfclerk.domain.TechniqueVersion
import com.normation.errors.*
import com.normation.inventory.domain.Version
import com.normation.rudder.MockGitConfigRepo
import com.normation.utils.FileUtils
import com.normation.zio.*
import org.junit.runner.RunWith
import org.specs2.mutable.Specification
import org.specs2.runner.JUnitRunner

@RunWith(classOf[JUnitRunner])
class ResourceFileServiceTest extends Specification {
  sequential

  private val repo    = MockGitConfigRepo()
  private val root    = repo.configurationRepositoryRoot
  private val service = new GitResourceFileService(repo.gitRepo)

  private def technique(category: String): EditorTechnique = {
    EditorTechnique(BundleName("foo"), Version("1.0"), "foo", category, Nil, "", "", Nil, Nil, Map.empty, None)
  }

  (root / "techniques" / "foo" / "1.0" / "resources").createDirectories() / "in_root" write "content"
  (root / "techniques" / "ncf_techniques" / "foo" / "1.0" / "resources").createDirectories() / "in_ncf" write "content"

  "resources of a technique are listed" >> {
    service.getResources(technique("ncf_techniques")).runNow must beEqualTo(List(ResourceFile("in_ncf", ResourceFileState.New)))
  }

  // a serialized technique ID is a path of two directories: it must stay usable as is to build a path
  "a category path and a serialized technique ID give the directory of the technique" >> {
    val id = TechniqueId(TechniqueName("foo"), TechniqueVersion.parse("1.0").getOrElse(throw new Exception("bad test version")))
    FileUtils.sanitizePath(root / "techniques", "ncf_techniques", id.serialize, "resources", "in_ncf").runNow.contentAsString must
    beEqualTo("content")
  }

  "resources are listed with extra / in the category" >> {
    service.getResources(technique("/ncf_techniques/")).runNow must beEqualTo(
      List(ResourceFile("in_ncf", ResourceFileState.New))
    )
  }

  "the root category is rejected" >> {
    service.getResources(technique("")).either.runNow must beLeft(beAnInstanceOf[SecurityError])
    service.cloneResourcesFromTechnique("from_root", "foo", "1.0", "").either.runNow must beLeft(beAnInstanceOf[SecurityError])
    service.cloneResourcesFromTechnique("from_root", "foo", "1.0", "/").either.runNow must beLeft(beAnInstanceOf[SecurityError])
    (root / "workspace" / "from_root").exists must beFalse
  }

  "resources out of the directory of the technique are not listed" >> {
    service.getResources(technique("../shared-files")).either.runNow must beLeft(beAnInstanceOf[SecurityError])
    service
      .getDraftResources("../techniques/foo", Version("1.0"))
      .either
      .runNow must beLeft(
      beAnInstanceOf[SecurityError]
    )
  }

  "resources reached with a link to another directory of the repository are not listed" >> {
    (root / "shared-files" / "foo" / "1.0" / "resources").createDirectories() / "secret" write "content"
    (root / "techniques" / "linked").symbolicLinkTo(root / "shared-files")
    service.getResources(technique("linked")).either.runNow must beLeft(beAnInstanceOf[SecurityError])
  }

  "clone copies the resources of a technique, then of a draft" >> {
    service.cloneResourcesFromTechnique("draft1", "foo", "1.0", "ncf_techniques").runNow
    service.cloneResourcesFromTechnique("draft2", "draft1", "1.0", "ncf_techniques").runNow
    (root / "workspace" / "draft2" / "1.0" / "resources" / "in_ncf").contentAsString must beEqualTo("content")
    service.getDraftResources("draft2", Version("1.0")).runNow must beEqualTo(List(ResourceFile("in_ncf", ResourceFileState.New)))
  }

  "clone rejects path traversal and writes nothing" >> {
    List(
      ("../escaped", "foo", "1.0", "ncf_techniques"),
      ("escaped", "../ncf_techniques/foo", "1.0", "ncf_techniques"),
      ("escaped", "foo", "..", "ncf_techniques"),
      ("escaped", "foo", "1.0", "../techniques/ncf_techniques")
    ).map {
      case (draft, id, version, category) =>
        service.cloneResourcesFromTechnique(draft, id, version, category).either.runNow must beLeft(beAnInstanceOf[SecurityError])
    }.reduce(_ and _)
    (root / "escaped").exists must beFalse
    (root / "workspace" / "escaped").exists must beFalse
  }
}
