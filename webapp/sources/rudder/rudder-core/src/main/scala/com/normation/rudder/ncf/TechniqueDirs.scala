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
import com.normation.utils.FileUtils

/*
 * Directories of editor techniques, and of their drafts, in the configuration repository:
 *   techniques/{category}/{id}/{version}/resources
 *   workspace/{draftId}/{version}/resources
 * The values can come from a user: the returned directory is always in `techniques` or `workspace`. It may not exist.
 */
object TechniqueDirs {
  private val techniques = "techniques"
  private val workspace  = "workspace"
  private val resources  = "resources"

  extension (configRepository: File) {
    def techniqueDir(category: String, id: BundleName, version: Version): IOResult[File] = {
      for {
        c   <- EditorTechnique.normalizeCategory(category).toIO
        dir <- FileUtils.sanitizePath(configRepository / techniques, c, id.value, version.value)
      } yield dir
    }

    def techniqueResourcesDir(category: String, id: BundleName, version: Version): IOResult[File] = {
      for {
        dir          <- configRepository.techniqueDir(category, id, version)
        resourcesDir <- FileUtils.sanitizePath(dir, resources)
      } yield resourcesDir
    }

    def draftDir(draftId: String, version: Version): IOResult[File] = {
      FileUtils.sanitizePath(configRepository / workspace, draftId, version.value)
    }

    def draftResourcesDir(draftId: String, version: Version): IOResult[File] = {
      for {
        dir          <- configRepository.draftDir(draftId, version)
        resourcesDir <- FileUtils.sanitizePath(dir, resources)
      } yield resourcesDir
    }
  }
}
