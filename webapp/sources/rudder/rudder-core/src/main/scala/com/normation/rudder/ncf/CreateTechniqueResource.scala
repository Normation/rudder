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

import com.normation.errors.*
import com.normation.rudder.domain.logger.TechniqueWriterLoggerPure
import com.normation.rudder.repository.xml.TechniqueArchiver
import com.normation.rudder.tenants.ChangeContext
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.StandardOpenOption
import zio.ZIO

/*
 * Create a resource file of a technique, or replace its content if it already exists, and commit it.
 */
trait CreateTechniqueResource {

  /*
   * The resource was sanitized by `TechniquePathSanitizer`: its file is strictly inside the `resources`
   * directory of the technique.
   */
  def createResource(resource: SanitizedTechniqueResource, content: Array[Byte])(implicit
      changeContext: ChangeContext
  ): IOResult[Unit]
}

class CreateTechniqueResourceImpl(
    archiver: TechniqueArchiver
) extends CreateTechniqueResource {

  // files read by git: a resource with such a name would change what is committed (e.g. a nested repository)
  private val gitFileNames = List(".git", ".gitignore", ".gitattributes", ".gitmodules")

  /*
   * A resource file is listed in the technique metadata, copied to the nodes and committed: its name (the real one,
   * without ".." and with symlinks resolved, given by the sanitizer) must be valid for all of them:
   * - no control character (not echoed in the message);
   * - no `\`, a path separator on Windows nodes;
   * - no git file name, in any directory.
   */
  private def checkFileName(name: String): IOResult[Unit] = {
    if (name.exists(_.isControl)) {
      ZIO.fail(Inconsistency("Resource name must not contain a control character"))
    } else if (name.contains('\\')) {
      ZIO.fail(Inconsistency(s"Resource name '${name}' must not contain '\\'"))
    } else if (name.split('/').exists(c => gitFileNames.contains(c.toLowerCase))) {
      ZIO.fail(
        Inconsistency(s"Resource name '${name}' must not contain a git file or directory (${gitFileNames.mkString(", ")})")
      )
    } else ZIO.unit
  }

  override def createResource(resource: SanitizedTechniqueResource, content: Array[Byte])(implicit
      changeContext: ChangeContext
  ): IOResult[Unit] = {
    for {
      _ <- checkFileName(resource.id.name.value)
      _ <- TechniqueWriterLoggerPure.debug(s"Creating resource ${resource.id.fileSystemPath}")
      // a resource can be in a sub-directory of `resources`, which may not exist yet: missing directories are created
      _ <- IOResult.attempt(s"Error when writing resource '${resource.id.fileSystemPath}'") {
             resource.file.parent.createDirectories()
             // NOFOLLOW_LINKS: a broken symlink is not resolved by `TechniquePathSanitizer` (its target does not exist),
             // writing through it would create its target, possibly outside of `resources`: it is refused
             Files.write(
               resource.file.path,
               content,
               StandardOpenOption.CREATE,
               StandardOpenOption.TRUNCATE_EXISTING,
               StandardOpenOption.WRITE,
               LinkOption.NOFOLLOW_LINKS
             )
           }
      _ <- archiver.saveResource(
             resource.id,
             resource.technique.category.split('/').toIndexedSeq,
             changeContext.modId,
             changeContext.actor,
             s"Creating resource '${resource.id.fileSystemPath}'"
           )
    } yield ()
  }
}
