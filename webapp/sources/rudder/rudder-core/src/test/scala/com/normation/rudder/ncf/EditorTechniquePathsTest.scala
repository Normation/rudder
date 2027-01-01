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

package com.normation.rudder.ncf

import com.normation.errors.*
import com.normation.inventory.domain.Version
import com.normation.rudder.MockGitConfigRepo
import com.normation.rudder.ncf.yaml.YamlTechniqueSerializer
import com.normation.zio.*
import org.junit.runner.RunWith
import org.specs2.mutable.Specification
import org.specs2.runner.JUnitRunner

@RunWith(classOf[JUnitRunner])
class EditorTechniquePathsTest extends Specification {
  private val repo      = MockGitConfigRepo()
  private val root      = repo.configurationRepositoryRoot
  private val paths     = new EditorTechniquePaths(root)
  private val resources = new GitResourceFileService(repo.gitRepo)

  private def technique(category: String, id: String, version: String): EditorTechnique = {
    EditorTechnique(BundleName(id), Version(version), "foo", category, Nil, "", "", Nil, Nil, Map.empty, None)
  }

  private def relative(dir: IOResult[better.files.File]): Either[RudderError, String] = {
    dir.map(d => root.path.toRealPath().relativize(d.path).toString).either.runNow
  }

  "the directory of a technique follows its category, whatever its slashes" >> {
    List("ncf_techniques", "/ncf_techniques", "ncf_techniques/")
      .map(c => relative(paths.technique(c, "foo", "1.0")) must beRight("techniques/ncf_techniques/foo/1.0"))
      .reduce(_ and _)
  }

  "a technique can be in the root category" >> {
    List("", "/").map(c => relative(paths.technique(c, "foo", "1.0")) must beRight("techniques/foo/1.0")).reduce(_ and _)
  }

  "category, ID and version can not change the directory of a technique" >> {
    List(
      ("../shared-files", "foo", "1.0"),
      ("ncf_techniques", "../../shared-files/foo", "1.0"),
      ("ncf_techniques", "../system/common", "1.0"), // still in `techniques`
      ("ncf_techniques", "foo", "../../x"),
      ("ncf_techniques", "", "1.0")
    ).map { case (c, id, v) => relative(paths.technique(c, id, v)) must beLeft }.reduce(_ and _)
  }

  "a draft can not designate a technique" >> {
    relative(paths.draft("../techniques/ncf_techniques/foo", "1.0")) must beLeft
  }

  "nothing is written for a refused technique" >> {
    val t = technique("ncf_techniques", "../../shared-files/poc_traversal", "1.0")
    (TechniqueWriterImpl.writeYaml(t)(root.pathAsString).either.runNow must beLeft) and
    ((root / "shared-files" / "poc_traversal").exists must beFalse)
  }

  "resources are listed for techniques in any category, then cloned in a draft" >> {
    List("ncf_techniques", "ncf_techniques/", "").map { c =>
      val t = technique(c, s"res_${c.replace('/', '_')}", "1.0")
      val f = paths.technique(t).runNow / EditorTechniquePaths.resources / "sub" / "file.txt"
      f.createFileIfNotExists(createParents = true)

      (resources.getResources(t).runNow must beEqualTo(List(ResourceFile("sub/file.txt", ResourceFileState.New)))) and {
        resources.cloneResourcesFromTechnique("draft_" + t.id.value, t.id.value, "1.0", c).runNow
        resources.getDraftResources("draft_" + t.id.value, "1.0").runNow.map(_.path) must beEqualTo(List("sub/file.txt"))
      }
    }.reduce(_ and _)
  }

  "a descriptor with a trailing slash in its category is still read" >> {
    val yaml = "id: foo\nversion: '1.0'\nname: foo\ncategory: 'ncf_techniques/'\nitems: []\n"
    new YamlTechniqueSerializer(resources).yamlToEditorTechnique(yaml).runNow must beRight
  }
}
