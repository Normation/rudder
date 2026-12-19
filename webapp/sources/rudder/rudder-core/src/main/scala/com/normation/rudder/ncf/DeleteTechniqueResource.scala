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

package com.normation.rudder.ncf

import better.files.File
import com.normation.cfclerk.domain.ResourceName
import com.normation.cfclerk.domain.TechniqueResourceIdByName
import com.normation.cfclerk.services.TechniqueRepository
import com.normation.errors.*
import com.normation.rudder.domain.logger.TechniqueWriterLoggerPure
import com.normation.rudder.repository.xml.TechniqueArchiver
import com.normation.rudder.tenants.ChangeContext
import com.normation.utils.FileUtils

/*
 * Delete a resource file of a technique, and commit the deletion.
 */
trait DeleteTechniqueResource {

  /*
   * The resource name comes from the user: it is sanitized against the technique `resources` directory.
   */
  def deleteResource(
      resourceId: TechniqueResourceIdByName
  )(implicit changeContext: ChangeContext): IOResult[Unit]
}

class DeleteTechniqueResourceImpl(
    archiver:            TechniqueArchiver,
    techniqueRepository: TechniqueRepository,
    baseConfigRepoPath:  String // root of config repos
) extends DeleteTechniqueResource {

  override def deleteResource(
      resourceId: TechniqueResourceIdByName
  )(implicit changeContext: ChangeContext): IOResult[Unit] = {
    for {
      categories   <- techniqueRepository.getTechniqueCategoriesBreadCrump(resourceId.techniqueId).map(_.map(_.id.name.value))
      resourcesDir <- FileUtils.sanitizePath(
                        File(baseConfigRepoPath),
                        ("techniques" :: categories.toList) :+
                        resourceId.techniqueId.name.value :+
                        resourceId.techniqueId.version.toString :+
                        "resources"
                      )
      name         <- ResourceName.sanitize(resourcesDir, resourceId.name)
      sanitizedId   = TechniqueResourceIdByName(resourceId.techniqueId, name)
      _            <- TechniqueWriterLoggerPure.debug(s"Deleting resource ${sanitizedId.fileSystemPath}")
      // the endpoint is idempotent: deleting a resource that does not exist (anymore) is not an error
      // a resource can be a directory: it is deleted with all its content. Symlinks are not followed.
      _            <- IOResult.attempt {
                        val resource = resourcesDir / name.value
                        if (resource.exists(using File.LinkOptions.noFollow)) resource.delete(linkOption = File.LinkOptions.noFollow)
                      }
      _            <- archiver.deleteResource(
                        sanitizedId.techniqueId,
                        sanitizedId,
                        categories,
                        changeContext.modId,
                        changeContext.actor,
                        s"Deleting resource '${sanitizedId.fileSystemPath}'"
                      )
    } yield ()
  }
}
