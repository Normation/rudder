/*
 *************************************************************************************
 * Copyright 2016 Normation SAS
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

package com.normation.rudder.hooks

import RunNuCommand.SudoRun
import SudoRun.*
import better.files.File
import com.normation.NamedZioLogger
import com.normation.errors.*
import com.normation.rudder.hooks.Cmd.sudoBinary
import com.normation.rudder.hooks.RunNuCommand.SudoRun
import com.normation.rudder.hooks.RunNuCommand.SudoRun.*
import com.normation.zio.*
import com.zaxxer.nuprocess.NuProcess
import com.zaxxer.nuprocess.NuProcessBuilder
import com.zaxxer.nuprocess.codec.NuAbstractCharsetHandler
import com.zaxxer.nuprocess.internal.BasePosixProcess
import enumeratum.Enum
import enumeratum.EnumEntry
import java.nio.CharBuffer
import java.nio.charset.CoderResult
import java.nio.charset.StandardCharsets
import java.nio.file.Path
import java.util
import zio.*
import zio.Duration.Infinity
import zio.syntax.*

/*
 * The goal of that file is to give a simple abstraction to run hooks in
 * rudder.
 *
 * Hooks are stored in a directory. All hooks from a directory are
 * run sequentially, so that side effects from one hook can be used
 * in the following if the user want so.
 * A hook which fails stop the process and error from stderr are used
 * for the reason of the failing.
 * A failed hook is decided by the return code: 0 mean success, anything
 * else is a failure.
 *
 * Hooks are asynchronously executed by default.
 */

/*
 * Information to run a set of commands.
 * All commands of a given set get the same parameters.
 * Parameters is an order list of strings, that can be empty.
 * It corresponds to anything separated by a white space in an
 * unix command line.
 *
 * environment is the exact environment of the command. When empty, a single placeholder variable
 * is set instead (see `RunNuCommand.emptyEnvPlaceholder`): starting a process with no environment
 * at all breaks some programs, for example sudo segfaults on Debian 13 (1.9.16p2-3+deb13u5,
 * fixed upstream in https://github.com/sudo-project/sudo/pull/604).
 *
 * cwd is the path for the current working directory for the command (ie for resolution of relative paths).
 * By default, it's the directory from which the application is started.
 */
final case class Cmd(
    cmdPath:     String,
    parameters:  List[String],
    environment: Map[String, String],
    cwdPath:     Option[String],
    sudoRun:     SudoRun
) {
  def display: String = s"${sudoRun match {
      case WithSudo            => s"$sudoBinary "
      case WithSudoPreserveEnv => s"$sudoBinary --preserve-env "
      case WithoutSudo         => ""
    }}${cmdPath} ${parameters.mkString(" ")}"
}

object Cmd {

  /**
    * Use correct `sudo` binary to run privileged commands.
    *
    * On Ubuntu >= 25.10, the default `sudo` implementation is `sudo-rs`, which does not
    * support `--preserve-env` in the same way as `sudo.ws` (the classic `sudo`). To provide the ability to avoid using
    * `sudo-rs` the rudder packaging enforce the installation of `sudo.ws` on the rudder server.
    *
    * To keep the behavior consistent, the webapp uses `/usr/bin/sudo.ws` if that binary
    * exists (i.e. for Ubuntu >= 25.10 distributions), and otherwise falls back to the plain `sudo` command resolved via the `PATH`.
    */
  def sudoBinary: String = {
    val SUDO_WS = "/usr/bin/sudo.ws"
    val file    = new java.io.File(SUDO_WS)
    if (file.exists()) SUDO_WS else "sudo"
  }
}

final case class CmdResult(code: Int, stdout: String, stderr: String) {

  /**
    * Display the attributes of this result, by default each on a new line with indentation
    */
  def debugString(sep: String = "\n "): String = s"code: ${code}${sep}stderr: ${stderr}${sep}stdout: ${stdout}"

  /**
    * Strips the stdout and stderr of the result, may be useful when matching with a regex or for display purpose
    */
  def strip: CmdResult = transform(_.strip)

  /**
    * Apply some transformation (e.g. sanitizing on stdout and stderr)
    */
  def transform(f: String => String): CmdResult = copy(stdout = f(stdout), stderr = f(stderr))

}

object RunNuCommand {

  sealed trait SudoRun extends EnumEntry
  object SudoRun       extends Enum[SudoRun] {
    case object WithSudo            extends SudoRun
    case object WithSudoPreserveEnv extends SudoRun
    case object WithoutSudo         extends SudoRun

    override def values: IndexedSeq[SudoRun] = findValues
  }

  val logger: NamedZioLogger = NamedZioLogger("command-runner")

  /*
   * Set as the only variable of a command run without environment
   */
  val emptyEnvPlaceholder: (String, String) = "RUDDER_EMPTY_ENV" -> "1"

  // we don't want NuCommand to log with its format which is totally broken along our, so we redefined it.
  // we don't really use that class but need that trick to be able to access protected fields.
  object SilentLogger extends BasePosixProcess(null) {
    import java.util.logging.*
    override def start(command: util.List[String], environment: Array[String], cwd: Path): NuProcess = null
    override def run(command:   util.List[String], environment: Array[String], cwd: Path): Unit      = {}
    def silent(): Unit = {
      BasePosixProcess.LOGGER.setLevel(java.util.logging.Level.WARNING)
      BasePosixProcess.LOGGER.setUseParentHandlers(false)
      val h = new ConsoleHandler()
      h.setFormatter(new SimpleFormatter() {
        private val format = "[%1$tFT%1$tT%1$tz] %2$-7s %3$s: %4$s\n"
        override def format(lr: LogRecord): String = {
          val msg = if (lr.getMessage == "Failed to start process") {
            "Failed to execute shell command from Rudder"
          } else lr.getMessage
          String.format(format, new java.util.Date(lr.getMillis), lr.getLevel.getName, msg, lr.getThrown.getMessage)
        }
      })
      BasePosixProcess.LOGGER.addHandler(h)
    }
  }
  SilentLogger.silent()

  /*
   * A helper class that creates a promise to handle the async termination of the NuProcess
   * command and signal the completion to the caller.
   * Exit code, stdout and stderr content are accumulated in CmdResult data structure.
   */
  private class CmdProcessHandler(promise: Promise[Nothing, CmdResult]) extends NuAbstractCharsetHandler(StandardCharsets.UTF_8) {
    val stderr = new java.lang.StringBuilder()
    val stdout = new java.lang.StringBuilder()

    override def onStderrChars(buffer: CharBuffer, closed: Boolean, coderResult: CoderResult): Unit = {
      while (!closed && buffer.hasRemaining) { stderr.append(buffer.get()) }
    }
    override def onStdoutChars(buffer: CharBuffer, closed: Boolean, coderResult: CoderResult): Unit = {
      while (!closed && buffer.hasRemaining) { stdout.append(buffer.get()) }
    }

    override def onExit(exitCode: Int): Unit = {
      ZioRuntime.unsafeRun(promise.succeed(CmdResult(exitCode, stdout.toString, stderr.toString)))
    }

    def run = promise
  }

  /**
   * Run a hook asynchronously.
   * The time limit should NEVER be set to 0 or Infinity, because it would cause process
   * to NEVER terminate if something not expected happen, like if the process
   * is waiting for stdin input.
   *
   * All that run method is non-blocking (but still I/O, there's a linux process
   * creation under the hood).
   * Waiting on the promise completion can be long, of course, depending on the
   * command executed.
   */
  def run(cmd: Cmd, limit: Duration = 30.minute): IOResult[Promise[Nothing, CmdResult]] = {
    /*
     * Some information about NuProcess command line: what NuProcess call "commands" is
     * actually the command (first item in the array) and its parameters (following items).
     * So typically, to execute "/bin/ls /tmp/foo", you can't do:
     * - new NuProcessBuilder("/bin/ls /tmp/foo") => will fail silently
     * But you need to say:
     * - new NuProcessBuilder("/bin/ls", "/tmp/foo")
     * And if you want to pass more arguments:
     * - new NuProcessBuilder("/bin/ls", "-la", "/tmp/foo")
     * This fails:
     * - new NuProcessBuilder("/bin/ls", "-la /tmp/foo") => fails with: /bin/ls : invalid option -- ' '
     *
     * If no time limit is given, something like
     * - new NuProcessBuilder("/bin/cat")
     * Will stall forever.
     *
     * Some interesting error code:
     * - Invocation of posix_spawn() failed, return code: 2, last error: 2
     *   => command not found
     * - Invocation of posix_spawn() failed, return code: 13, last error: 13
     *   => bad permission
     *
     *
     */
    import scala.jdk.CollectionConverters.*
    val errorMsg = s"Error when executing command ${cmd.display}"
    val command  = (cmd.sudoRun match {
      case WithSudo            => sudoBinary :: Nil
      case WithSudoPreserveEnv => sudoBinary :: "--preserve-env" :: Nil
      case WithoutSudo         => Nil
    }) ::: cmd.cmdPath :: cmd.parameters

    (for {
      _             <- ZIO.when(limit == Infinity || limit.toMillis <= 0) {
                         logger.warn(
                           s"No duration limit set for command '${cmd.display}'. " +
                           "That can create a pill of zombies if termination of the command is not correct"
                         )
                       }
      promise       <- Promise.make[Nothing, CmdResult]
      handler        = new CmdProcessHandler(promise)
      environment    = if (cmd.environment.isEmpty) Map(emptyEnvPlaceholder) else cmd.environment
      processBuilder = new NuProcessBuilder(command.asJava, environment.asJava)
      _              = setCwd(processBuilder, cmd.cwdPath)
      _             <- IOResult.attempt(errorMsg)(processBuilder.setProcessListener(handler))

      /*
       * The start process is nasty:
       * - it can return null if something goes wrong,
       * - even if everything goes OK, it can write stacktrace in our logs,
       *   see: https://github.com/brettwooldridge/NuProcess/issues/63
       * In the meantime, we silent the logger, and we check for return code of min value with
       * commons use cases:
       *
       * It is non-blocking though, as the blocking part is done in the spwaned thread.
       */
      process <- IOResult.attempt(errorMsg)(processBuilder.start())
      _       <- if (process == null) {
                   Unexpected(s"Error: unable to start native command ${cmd.display}").fail
                 } else {
                   // that class#method does not accept interactive mode
                   // this part can block, waiting for things to complete
                   IOResult
                     .attempt(errorMsg) {
                       process.closeStdin(true)
                       process.waitFor(limit.toMillis, java.util.concurrent.TimeUnit.MILLISECONDS)
                     }
                     .forkDaemon
                 }
    } yield {
      promise
    })
  }

  /*
   * Set the current working directory for the command execution. Only does that is:
   * - the path exists
   * - the path is a directory
   */
  private[hooks] def setCwd(builder: NuProcessBuilder, optCwd: Option[String]): Unit = {
    optCwd.foreach { cwd =>
      val f = File(cwd)
      if (f.exists && f.isDirectory) {
        builder.setCwd(f.path)
      }
    }
  }

}
