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
import com.normation.cfclerk.domain.TechniqueId
import com.normation.cfclerk.domain.TechniqueName
import com.normation.cfclerk.domain.TechniqueResourceIdByName
import com.normation.cfclerk.domain.TechniqueVersion
import com.normation.errors.*
import com.normation.rudder.ncf.ResourceFileService.Paths.RESOURCESDIR
import com.normation.utils.FileUtils
import com.normation.utils.FileUtils.FileError.OutsideBaseDir
import zio.*

/*
 * A resource of a technique whose name was sanitized by `TechniquePathSanitizer`, the only one able to build it:
 * a service taking it can not be given a name coming unchecked from a user.
 * `technique` is the technique of the resource in the technique editor, `id` has the real name of the resource,
 * relative to the `resources` directory (e.g. a symlink "link" to "resources/files" gives "files"), and `file`
 * is its real path, strictly inside the `resources` directory.
 */
final case class SanitizedTechniqueResource private[ncf] (
    technique: EditorTechnique,
    id:        TechniqueResourceIdByName,
    file:      File
)

/*
 * Security of the files of the techniques: a path to a technique file built from a user input must go
 * through this service before the file is accessed, so that it can not designate a file outside of the technique.
 */
trait TechniquePathSanitizer {

  /*
   * The file of a resource, from the technique name, technique version and resource name given by the user:
   * the technique must be known by the technique editor (it gives the directory of the technique), and the real
   * path of the resource (symlinks are resolved) must be strictly inside the `resources` directory of the technique.
   */
  def resourceFile(
      techniqueName:    String,
      techniqueVersion: String,
      resourceName:     ResourceName
  ): IOResult[SanitizedTechniqueResource]
}

class TechniquePathSanitizerImpl(
    techniqueReader:    EditorTechniqueReader,
    baseConfigRepoPath: String // root of config repos
) extends TechniquePathSanitizer {

  /*
   * Why the resource is not simply checked with `FileUtils.sanitizePath(resourcesDir, name)`:
   * a technique without resource has no `resources` directory (it is created with the first resource), and
   * `FileUtils.sanitizePath` always rejects a path when its base directory does not exist.
   * So the check is done in two steps, which work whether `resources` exists or not:
   * 1. `FileUtils.sanitizePath` against the technique directory, which always exists: symlinks are resolved,
   *    and a path going out of the technique is rejected (e.g. "../../other_technique/file");
   * 2. the real path must also be inside `resources`: a path to another file of the technique is rejected
   *    (e.g. "../technique.yml"). It is a comparison of paths: `resources` does not need to exist.
   * `attemptZIO`: building the path throws on an invalid character (e.g. NUL).
   */
  override def resourceFile(
      techniqueName:    String,
      techniqueVersion: String,
      resourceName:     ResourceName
  ): IOResult[SanitizedTechniqueResource] = {
    val name = resourceName.value
    for {
      version     <- ZIO.fromEither(TechniqueVersion.parse(techniqueVersion)).mapError(s => Unexpected(s))
      techniqueId  = TechniqueId(TechniqueName(techniqueName), version)
      // fail before touching any file if the technique is not known by the technique editor
      technique   <- techniqueReader
                       .getTechnique(BundleName(techniqueName), version.version.toVersionString)
                       .notOptional(s"Could not find technique '${techniqueId.serialize}' in the technique editor")
      dir         <- FileUtils.sanitizePath(File(baseConfigRepoPath), technique.path.toString)
      // not resolved: if `resources` were a symlink to the technique directory, its real path would accept
      // every file of the technique (e.g. "technique.yml")
      resourcesDir = dir / RESOURCESDIR
      // 1. inside the technique directory
      resource    <- IOResult.attemptZIO(s"Resource name '${name}' is not a valid path")(
                       FileUtils.sanitizePath(dir, List(RESOURCESDIR, name))
                     )
      // 2. inside the `resources` directory
      _           <- ZIO.unless(resource.path.startsWith(resourcesDir.path))(
                       ZIO.fail(OutsideBaseDir(resource.nameOption, resource))
                     )
      // and not the `resources` directory itself (e.g. "" or "files/..")
      _           <- ZIO.when(resource.path == resourcesDir.path)(
                       ZIO.fail(Inconsistency(s"Resource name '${name}' does not designate a file of the technique"))
                     )
    } yield {
      SanitizedTechniqueResource(
        technique,
        TechniqueResourceIdByName(techniqueId, ResourceName(resourcesDir.relativize(resource).toString)),
        resource
      )
    }
  }
}
