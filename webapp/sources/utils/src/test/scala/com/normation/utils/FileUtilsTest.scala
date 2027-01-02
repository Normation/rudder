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
import better.files.File.root
import com.normation.errors.SecurityError
import com.normation.errors.SystemError
import com.normation.utils.FileUtils.*
import com.normation.zio.ZioRuntime
import org.joda.time.DateTime
import org.joda.time.format.ISODateTimeFormat
import org.junit.runner.RunWith
import org.specs2.mutable.Specification
import org.specs2.runner.JUnitRunner

@RunWith(classOf[JUnitRunner])
class FileUtilsTest extends Specification {
  import FileError.*

  // Setup temporary test files
  val tmp:      File = File(s"/tmp/rudder-test-shared-files/${DateTime.now.toString(ISODateTimeFormat.dateTime())}")
  tmp.createDirectoryIfNotExists(createParents = true)
  val folder1:  File = tmp / "folder1"
  folder1.createDirectoryIfNotExists()
  val file1:    File = folder1 / "file1"
  file1.createFile()
  val file2:    File = tmp / "file2"
  file2.createFile()
  val symlink1: File = tmp / "symlink1"
  symlink1.symbolicLinkTo(File("/etc"))

  // we want to allow when both jail dir is a symlinked dir and target actually remains in it
  val folder2: File = tmp / "folder2"
  folder2.symbolicLinkTo(folder1)
  val file3:   File = folder2 / "file3"
  file3.createFile()

  // a symlinked *ancestor* pointing outside the jail, used to check the create/write path:
  // the leaf itself does not exist yet, so containment must still be checked against the real target.
  val linkToEtc: File = tmp / "linkToEtc"
  linkToEtc.symbolicLinkTo(File("/etc"))

  "sanitize valid path" >> {
    val tail = "/file2"
    val res  = ZioRuntime.unsafeRun(sanitizePath(tmp, tail).either)
    res.map(_.pathAsString) must beRight(beEqualTo(tmp.toString() + "/file2"))
  }

  "sanitize splits each path on /" >> {
    List(
      List("folder1", "new..dir", "1.0", "file"),
      List("folder1/new..dir/1.0/file"),
      List("folder1/new..dir", "1.0/file"),
      List("/folder1/", "//new..dir//1.0/", "/file"),
      List("/", "folder1", "new..dir/1.0", "file")
    ).map { paths =>
      val res = ZioRuntime.unsafeRun(sanitizePath(tmp, paths*).either)
      res.map(_.pathAsString) must beRight(beEqualTo(tmp.toString() + "/folder1/new..dir/1.0/file"))
    }.reduce(_ and _)
  }

  "sanitize accepts the base directory" >> {
    List(List(), List("/")).map { paths =>
      ZioRuntime.unsafeRun(sanitizePath(tmp, paths*).either).map(_.pathAsString) must beRight(beEqualTo(tmp.toString()))
    }.reduce(_ and _)
  }

  "sanitize non-existing valid path" >> {
    val tail = "/file42"
    val res  = ZioRuntime.unsafeRun(sanitizePath(tmp, tail).either)
    res.map(_.pathAsString) must beRight(beEqualTo(tmp.toString() + "/file42"))
  }

  "sanitize does prevent for traversal" >> {
    val tail = "/../../.."
    val res  = ZioRuntime.unsafeRun(sanitizePath(tmp, tail).either)
    (res must beLeft(beAnInstanceOf[SecurityError])) and (res must beLeft(InvalidPathElement("..")))
  }

  "sanitize rejects a part which is not a name, even when the path stays in the jail dir" >> {
    List(
      ""           -> "",
      "."          -> ".",
      ".."         -> "..",
      "../file2"   -> "..",
      "a/../file2" -> "..",
      "a/.."       -> "..",
      "a/./b"      -> ".",
      "a/b\\c"     -> "b\\c",
      "a/b\u0000"  -> "b\u0000"
    ).map {
      case (path, invalid) =>
        ZioRuntime.unsafeRun(sanitizePath(tmp, "folder1", path).either) must beLeft(beEqualTo(InvalidPathElement(invalid)))
    }.reduce(_ and _)
  }

  "sanitize several paths does not follow symlinks out of the jail dir" >> {
    val res = ZioRuntime.unsafeRun(sanitizePath(tmp, "linkToEtc", "passwd_new").either)
    res must beLeft(OutsideBaseDir(Some("passwd_new"), root / "etc" / "passwd_new"))
  }

  "sanitize does not follow symlinks in the target" >> {
    val tail = "/symlink1"
    val res  = ZioRuntime.unsafeRun(sanitizePath(tmp, tail).either)
    (res must beLeft(beAnInstanceOf[SecurityError])) and (res must beLeft(OutsideBaseDir(Some("symlink1"), root / "etc")))
  }

  "the error for a file outside of the jail dir does not tell where it is" >> {
    val res = ZioRuntime.unsafeRun(sanitizePath(tmp, "linkToEtc/passwd_new").either)
    res.left.map(_.fullMsg) must beLeft(contain("passwd_new") and not(contain("/etc")))
  }

  "sanitize does not follow a symlinked ancestor on the create/write path" >> {
    // the leaf `passwd_new` does not exist, but its ancestor `linkToEtc` escapes the jail
    val tail = "/linkToEtc/passwd_new"
    val res  = ZioRuntime.unsafeRun(sanitizePath(tmp, tail).either)
    (res must beLeft(beAnInstanceOf[SecurityError])) and
    (res must beLeft(OutsideBaseDir(Some("passwd_new"), root / "etc" / "passwd_new")))
  }

  "sanitize resolve jail dir and correctly check existing real path" >> {
    val tail = "/file1"
    val res  = ZioRuntime.unsafeRun(sanitizePath(folder2, tail).either)
    res.map(_.pathAsString) must beRight(beEqualTo(tmp.toString + "/folder1/file1"))
  }

  "sanitize resolve jail dir when it does not exist yet" >> {
    val res = ZioRuntime.unsafeRun(sanitizePath(folder2 / "new_dir", "file").either)
    res.map(_.pathAsString) must beRight(beEqualTo(tmp.toString + "/folder1/new_dir/file"))
  }

  "sanitize does not accept a directory whose name starts like the jail dir" >> {
    (tmp / "jail").createDirectoryIfNotExists()
    (tmp / "jail-other").createDirectoryIfNotExists()
    (tmp / "jail" / "link").symbolicLinkTo(tmp / "jail-other")
    val res = ZioRuntime.unsafeRun(sanitizePath(tmp / "jail", "link").either)
    res must beLeft(OutsideBaseDir(Some("link"), tmp / "jail-other"))
  }

  "sanitize rejects a link which can't be resolved, because writing to it would create its target" >> {
    val dir = (tmp / "links").createDirectoryIfNotExists()
    (dir / "dangling").symbolicLinkTo(tmp / "not-created")
    (dir / "loop").symbolicLinkTo(dir / "loop")
    List(List("dangling"), List("dangling", "file"), List("loop"), List("loop", "file")).map { paths =>
      ZioRuntime.unsafeRun(sanitizePath(dir, paths*).either) must beLeft(beAnInstanceOf[SystemError])
    }.reduce(_ and _)
  }

  "sanitize returns an error for a name that the file system can't encode" >> {
    val loneSurrogate = 0xd800.toChar.toString
    ZioRuntime.unsafeRun(sanitizePath(tmp, loneSurrogate).either) must beLeft(beAnInstanceOf[SystemError])
  }

  "sanitize resolve jail dir and correctly allow a file in created in it" >> {
    val tail = "/file3"
    val res  = ZioRuntime.unsafeRun(sanitizePath(folder2, tail).either)
    res.map(_.pathAsString) must beRight(beEqualTo(tmp.toString + "/folder1/file3"))
  }
}
