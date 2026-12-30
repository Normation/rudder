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

import better.files.File
import com.normation.cfclerk.domain.TechniqueCategoryId
import com.normation.errors.*
import com.normation.utils.FileUtils

/*
 * The directories of editor techniques in the configuration repository.
 * Category, ID and version come from users: their directories are only built here, where they are checked.
 */
class EditorTechniquePaths(configRepo: File) {

  // techniques/<category>/<id>/<version>
  def technique(category: String, id: String, version: String): IOResult[File] = {
    // `buildId` ignores empty elements, like everywhere a category path is read
    val categories = TechniqueCategoryId.buildId(category).getPathFromRoot.tail.map(_.value)
    FileUtils.sanitizeElements(configRepo / "techniques", categories ::: id :: version :: Nil)
  }

  def technique(t: EditorTechnique): IOResult[File] = technique(t.category, t.id.value, t.version.value)

  // workspace/<draft id>/<version>
  def draft(draftId: String, version: String): IOResult[File] = {
    FileUtils.sanitizeElements(configRepo / "workspace", draftId :: version :: Nil)
  }
}

object EditorTechniquePaths {
  // in the directory of a technique or of a draft
  val resources = "resources"
}
