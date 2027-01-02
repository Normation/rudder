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

package com.normation.utils

import better.files.File
import cats.syntax.traverse.*
import com.normation.errors.*
import scala.annotation.tailrec
import zio.ZIO
import zio.syntax.*

object FileUtils {

  /**
    * Our representation of error related to file handling and I/O
    */
  sealed trait FileError

  object FileError {

    /**
      * Subcase of error for the logic of handling a file, which should be within a contained path to avoid path traversal.
      * It is an important security error.
      * The message is displayed to API users, so it does not have `realPath`, which can be the target of a symlink.
      */
    case class OutsideBaseDir(filename: Option[String], realPath: File) extends FileError with SecurityError {
      override def msg: String = s"Unauthorized access to file ${filename.getOrElse("without name")}"
    }

    /**
      * A value used as the name of one file or directory is not one.
      */
    case class InvalidPathElement(value: String) extends FileError with SecurityError {
      override def msg: String = s"'${value}' is not a valid file or directory name"
    }

  }

  import FileError.*

  /**
   * Resolve symlinks on the deepest *existing* ancestor of `file` with `toRealPath`, then re-append
   * (and lexically normalize) the still-non-existing trailing components.
   *
   * `toRealPath` only resolves paths that exist on disk. On a create/write path the target itself does
   * not exist yet, so a naive `file.exists()`-guarded resolution leaves a symlinked *ancestor* (e.g.
   * `<base>/link -> /etc`, then `<base>/link/newfile`) unresolved and the containment check becomes a
   * purely lexical `startsWith` that a symlink defeats. Resolving the deepest existing ancestor closes
   * that hole while still returning the real, symlink-free path for the containment test below.
   *
   * A link whose target does not exist does exist itself, so links are not followed to look for the deepest existing
   * ancestor. `toRealPath` then throws on a dangling link or on a loop: writing to a dangling link would create its target,
   * which can be anywhere.
   */
  private def resolveDeepestExisting(file: File): File = {
    @tailrec
    def rec(current: File, tail: List[String]): File = {
      if (current.exists(using File.LinkOptions.noFollow)) {
        // symlinks in the existing prefix are resolved by `toRealPath`; the non-existing tail is
        // re-appended and `/` normalizes away any remaining `.`/`..` lexically.
        File(tail.foldLeft(File(current.path.toRealPath()).path)((p, c) => p.resolve(c)).normalize())
      } else {
        current.parentOption match {
          case Some(parent) => rec(parent, current.name :: tail)
          case None         => File(tail.foldLeft(current.path)((p, c) => p.resolve(c)).normalize())
        }
      }
    }
    rec(file, Nil)
  }

  /**
   * Check that `file` is contained into `baseFolder` after normalization. Return the normalized File.
   */
  private def checkSanitizedIsIn(baseFolder: File, file: File): IOResult[File] = {
    // We also want to resolve symlinks before checking, let's resort to Java's `toRealPath`
    for {
      // resolve symlinks even when the base or the target does not exist yet, so a symlinked ancestor cannot
      // escape the jail on the create/write path (see `resolveDeepestExisting`).
      realBasePath <- IOResult.attempt(resolveDeepestExisting(baseFolder))
      realFilePath <- IOResult.attempt(resolveDeepestExisting(file))
      // compare path elements, so the base directory itself is accepted. `File#contains` would refuse a base that does not
      // exist yet.
      withinBase    = realFilePath.path.startsWith(realBasePath.path)
      _            <- ZIO.when(!withinBase)(OutsideBaseDir(file.nameOption, realFilePath).fail)
    } yield {
      realFilePath
    }
  }

  /**
   * Check that a value is the name of one file or directory: not empty, not `.` or `..`, no separator nor NUL
   */
  def isPathElement(s: String): Boolean = {
    s.nonEmpty && s != "." && s != ".." && !s.exists(c => c == '/' || c == '\\' || c == '\u0000')
  }

  /**
   * Split a path on `/` into names of files or directories. Leading, trailing and repeated `/` are ignored, so `/` has no
   * name. Fail on an empty path (a missing value) and on a part that is not a name, `..` included.
   */
  private[normation] def splitPath(path: String): PureResult[List[String]] = {
    if (path.isEmpty) Left(InvalidPathElement(path))
    else path.split('/').toList.filter(_.nonEmpty).traverse(e => Either.cond(isPathElement(e), e, InvalidPathElement(e)))
  }

  /**
   * Return the real path of the file found by following `paths`, one after the other, from `baseFolder`.
   * Each one can be a name or a path, for example a category and a serialized technique ID:
   *   sanitizePath(techniques, "ncf_techniques/web", "my_technique/1.0")
   * They are split with `splitPath`, and the result is in `baseFolder` even when there are symlinks. So `baseFolder` must
   * have all the directories that don't come from an input: `repository / "techniques"`, not `repository`.
   * Fail on a link that can't be resolved (dangling link, loop). See ADR 30524 for the rules and the limits.
   */
  def sanitizePath(baseFolder: File, paths: String*): IOResult[File] = {
    for {
      names <- paths.toList.flatTraverse(splitPath).toIO
      // throws on a name that the file system can't encode
      file  <- IOResult.attempt(names.foldLeft(baseFolder)(_ / _))
      safe  <- checkSanitizedIsIn(baseFolder, file)
    } yield safe
  }
}
