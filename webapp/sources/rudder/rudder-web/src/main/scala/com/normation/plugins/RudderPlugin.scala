/*
 *************************************************************************************
 * Copyright 2011 Normation SAS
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

package com.normation.plugins

import bootstrap.liftweb.Boot
import bootstrap.liftweb.ClassPathResource
import bootstrap.liftweb.ConfigResource
import bootstrap.liftweb.FileSystemResource
import bootstrap.liftweb.RudderProperties
import com.normation.errors.IOResult
import com.normation.plugins.*
import com.normation.plugins.cli.RudderPackagePlugin
import com.normation.plugins.cli.RudderPackagePlugin.LicenseInfo.*
import com.normation.plugins.cli.RudderPackageService
import com.normation.rudder.AuthorizationType
import com.normation.rudder.domain.logger.ApplicationLogger
import com.normation.rudder.rest.EndpointSchema
import com.normation.rudder.rest.data.JsonPluginDetails
import com.normation.rudder.rest.data.JsonPluginInstallStatus
import com.normation.rudder.rest.data.JsonPluginLicense
import com.normation.utils.*
import com.normation.utils.PartType.*
import com.normation.utils.Separator.Dot
import com.normation.utils.Separator.Minus
import com.normation.utils.VersionPart.*
import com.normation.zio.*
import com.typesafe.config.Config
import com.typesafe.config.ConfigFactory
import io.scalaland.chimney.Transformer
import io.scalaland.chimney.syntax.*
import net.liftweb.common.Empty
import net.liftweb.common.Full
import net.liftweb.http.RedirectWithState
import net.liftweb.sitemap.Loc.TestAccess
import net.liftweb.sitemap.Menu
import scala.xml.NodeSeq
import zio.Chunk
import zio.Ref
import zio.UIO

final case class RudderPluginVersion private (rudderAbi: Version, pluginVersion: Version) {

  override def toString: String = rudderAbi.toVersionStringNoEpoch + "-" + pluginVersion.toVersionString
}

object RudderPluginVersion {

  // a special value used to indicate a plugin version parsing error
  def PARSING_ERROR(badVersion: String): RudderPluginVersion = {
    val vr = Version(0, Numeric(0), After(Dot, Numeric(0)) :: After(Dot, Numeric(1)) :: Nil)
    val vp = Version(
      0,
      Numeric(0),
      After(Dot, Numeric(0)) :: After(Dot, Numeric(1)) :: After(Minus, Chars("ERROR-PARSING-VERSION: " + badVersion)) :: Nil
    )
    new RudderPluginVersion(vr, vp)
  }

  /*
   * That method will create a plugin version from a string.
   * It may fails if the pattern is not one known for rudder plugin, which is:
   * (A.B(.C)(post1))-(x.y(.z)(post2))
   * Where part between parenthesis are optionnal,
   * A,B,x,y,z are non-empty list of digits,
   * A.B(.C)(post1) are Rudder major.minor.patch version, with patch = 0 if not specified
   * x.y(.z) are plugin major.minor.patch version - if patch not specified, assumed to be 0,
   * postN is any non blank/control char list (ex: ~alpha1)
   *
   */
  def from(version: String): Option[RudderPluginVersion] = {
    // the structure of our plugin is not really version-parsing friendly.
    // We need to split on "-" which can also be a postfix separator. So
    // we assume that there is always a digit just after the rudder/plugin "-" separator. And that the
    // pattern "-digit" happens only one time.
    val pattern = """(\S+)-(\d\S+)?""".r.pattern
    val matcher = pattern.matcher(version)
    if (matcher.matches) {

      (ParseVersion.parse(matcher.group(1)), ParseVersion.parse(matcher.group(2))) match {
        case (Right(rv), Right(pv)) => Some(RudderPluginVersion(rv, pv))
        case (x, y)                 => None
      }

    } else {
      None
    }
  }

  // normalize rudderVersion and pluginVersion to have at least 3 digits
  def normalize(v: Version): Version = {
    v match {
      // at least 3 digits
      case ok @ Version(_, _, After(Dot, _: Numeric) :: After(Dot, _: Numeric) :: tail) => ok
      // only 2 - add one 0
      case Version(epoch, major, After(Dot, minor: Numeric) :: tail)                    =>
        Version(epoch, major, After(Dot, minor) :: After(Dot, Numeric(0)) :: tail)
      // only 1 - add two 0
      case Version(epoch, major, tail)                                                  =>
        Version(epoch, major, After(Dot, Numeric(0)) :: After(Dot, Numeric(0)) :: tail)
    }
  }

  def apply(rudderVersion: Version, pluginVersion: Version): RudderPluginVersion = {
    new RudderPluginVersion(normalize(rudderVersion), normalize(pluginVersion))
  }
}

final case class PluginName(value: String) {
  if (null == value || value.length == 0) {
    ApplicationLogger.error("A plugin name can not be null nor empty")
    throw new IllegalArgumentException("A plugin name can not be null nor empty")
  }
}

object RudderPluginDef {
  extension (self: RudderPluginDef) {
    def currentLicense: Option[PluginLicense] = {
      self.status.current match {
        case RudderPluginLicenseStatus.EnabledNoLicense            => None
        case RudderPluginLicenseStatus.EnabledWithLicense(license) => Some(license)
        case RudderPluginLicenseStatus.Disabled(_, license)        => license
      }
    }

    def disabledReason: Option[String] = {
      self.status.current match {
        case RudderPluginLicenseStatus.EnabledNoLicense      => None
        case RudderPluginLicenseStatus.EnabledWithLicense(_) => None
        case RudderPluginLicenseStatus.Disabled(reason, _)   => Some(reason)
      }
    }

    private def installStatus: PluginInstallStatus = {
      self.status.current match {
        case RudderPluginLicenseStatus.EnabledNoLicense      => PluginInstallStatus.Enabled
        case RudderPluginLicenseStatus.EnabledWithLicense(_) => PluginInstallStatus.Enabled
        case RudderPluginLicenseStatus.Disabled(_, _)        => PluginInstallStatus.Disabled
      }
    }
  }

  // transformer needs to be defined here (not in JsonPluginDetails) because RudderPluginDef is in web
  implicit val transformerJsonPluginDetails: Transformer[RudderPluginDef, JsonPluginDetails] = {
    Transformer
      .define[RudderPluginDef, JsonPluginDetails]
      .withFieldComputed(_.name, _.name.value)
      .withFieldComputed(_.shortName, _.shortName)
      .withFieldComputed(_.description, _.description.toString())
      .withFieldComputed(_.version, _.version.pluginVersion.toVersionStringNoEpoch)
      .withFieldComputed(_.status, _.installStatus.transformInto[JsonPluginInstallStatus])
      .withFieldComputed(_.statusMessage, _.disabledReason)
      .withFieldComputed(_.license, _.currentLicense.map(_.transformInto[JsonPluginLicense]))
      .buildTransformer
  }
  // transformer needs to be defined here (not in Plugin) because RudderPluginDef is in web
  implicit val transformerPlugin:            Transformer[RudderPluginDef, Plugin]            = {
    Transformer
      .define[RudderPluginDef, Plugin]
      .withFieldConst(_.pluginType, PluginType.Webapp)
      .withFieldComputed(_.name, _.shortName) // the RudderPluginDef name is used in plugins themselves
      .withFieldComputed(_.description, _.description.toString())
      .withFieldComputed(_.version, p => Some(p.version.pluginVersion.toVersionStringNoEpoch))
      .withFieldComputed(_.pluginVersion, _.version.pluginVersion)
      .withFieldComputed(_.abiVersion, _.version.rudderAbi)
      .withFieldComputed(_.status, _.installStatus)
      .withFieldComputed(_.statusMessage, _.disabledReason)
      .withFieldComputed(_.license, _.currentLicense)
      .withFieldComputed(
        _.errors,
        plugin => {
          plugin.status.current match {
            case RudderPluginLicenseStatus.EnabledNoLicense            => List.empty
            case RudderPluginLicenseStatus.EnabledWithLicense(license) =>
              PluginError
                .fromRudderLicensedPlugin(plugin.version.pluginVersion, AbiVersion(plugin.version.rudderAbi), license)

            case RudderPluginLicenseStatus.Disabled(reason, details) =>
              PluginError
                .fromRudderDisabledPlugin(plugin.version.pluginVersion, AbiVersion(plugin.version.rudderAbi), reason, details)
          }
        }
      )
      .buildTransformer
  }
}

object SharedMenuAccess {
  private val checks: Ref[Map[String, List[TestAccess]]] = Ref.make(Map.empty[String, List[TestAccess]]).runNow

  def register(menuName: String, access: TestAccess): UIO[Unit] = {
    checks.update(m => m.updatedWith(menuName)(accesses => Some(access :: accesses.getOrElse(Nil))))
  }

  def testAccess(menuName: String): TestAccess = TestAccess { () =>
    // TestAccess.func() runs the access check: Full(response) = denied (Lift sends that response), Empty/Failure = granted
    checks.get.runNow.getOrElse(menuName, Nil).map(_.func()) match {
      // there was no entry for this menu, redirect to index, unreachable as always called after registration for now.
      case Nil                                  => Full(RedirectWithState("/secure/index", Boot.redirection))
      // There was at list one accepted check
      case results if results.exists(_.isEmpty) => Empty
      // There is no accepted access, send back first one
      case denied :: _                          => denied

    }
  }
}

/**
 * Definition of a rudder plugins
 */
trait RudderPluginDef {

  /**
   * The name of the plugin, used as the plugin
   * key for plugin resolution.
   * Two different plugin may have the same key
   * to allow overriding or redefinition.
   * The fully qualified name of the plugin definition
   * class will be used as an id (not that one).
   */
  def name: PluginName

  /**
   * Plugin short-name as a string. It can be used as an identifier
   * if all your plugins come from Rudder (and so plugin name and
   * plugin shortName are the same modulo "rudder-plugin-" prefix).
   */
  def shortName: String

  def displayName: String = name.value

  /**
   * The id of the plugin. It uniquely identify a
   * plugin for rudder.
   * The fully qualified name of the plugin if used
   * for that.
   */
  final lazy val id: String = this.getClass.getName

  /**
   * A description of the module, expected to be displayed to
   * end user.
   */
  def description: NodeSeq

  /**
   * Full (i.e with Rudder version) version of the plugin.
   * For example: 7.1.5-2.3.0 for a plugin in version 2.3.0 compile against rudder 7.1.5.
   *
   * It is composed of rudderAbi version: this is the version of rudder used to build the plugin
   * (ie the 7.1.5 part in version example)
   * And of plugin own version (ie the 2.3.0 part in version example).
   */
  def version: RudderPluginVersion

  /**
   * Additional information about the version. I.E : "technical preview"
   */
  def versionInfo: Option[String]

  /*
   * Information about the plugin activation status
   * and license information.
   * In implementation, by default use
   * com.normation.plugins.AlwaysEnabledPluginStatus
   */
  def status: PluginStatus

  /*
   * If the plugin contributes APIs, they must be declared here.
   */
  def apis: Option[PluginLiftApiModuleProvider[? <: EndpointSchema]] = None

  /**
   * The init method of the plugin. It will be called
   * at each at start of the application, so do not put
   * one-time-ever init on here.
   *
   * On the other hand, snippet registration
   * and the like should go here.
   */
  def init: Unit

  /**
   * Provide a sitemap mutator to add that
   * plugin entries in the menu
   */
  def updateSiteMap(menus: List[Menu]): List[Menu] = menus

  def basePackage: String

  /*
   * Utility method that checks for menu access depending
   * on plugin activation status
   */
  def testMenuAccess(requiredAuthz: AuthorizationType*): TestAccess = {
    Boot.needPermsWith(status.isEnabled(), requiredAuthz*)
  }

  def sharedMenuAccess(menuName: String, requiredAuthz: AuthorizationType*): TestAccess = {
    SharedMenuAccess.register(menuName, testMenuAccess(requiredAuthz*)).runNow
    SharedMenuAccess.testAccess(menuName)
  }

  /**
   * A list of config files to get properties from.
   * If some properties are defined in different config files,
   * the will be overridden (the last in the sequence win).
   */
  def configFiles: Seq[ConfigResource]

  /**
   * Build the map of config properties.
   */
  lazy val config: Config = {
    val configs = configFiles.map {
      case ClassPathResource(name)  => ConfigFactory.load(name)
      case FileSystemResource(file) => ConfigFactory.load(ConfigFactory.parseFile(file))
    }

    if (configs.isEmpty) {
      RudderProperties.config
    } else {
      configs.reduceLeft[Config] {
        case (config, newConfig) =>
          newConfig.withFallback(config)
      }
    }
  }

}

/*
 * The plugin modules: it provides a pluginDef.
 * Given the plombing, it must:
 * - be an object
 * - be in package bootstrap.rudder.plugin
 */
trait RudderPluginModule {
  def pluginDef: RudderPluginDef
}

/**
  * Implementation of service to manage plugin installed on the system.
  * Uses information from registered plugin joined with rudder package plugins to get plugin details
  */
class PluginsServiceImpl(
    rudderPackageService: RudderPackageService,
    pluginDefs:           => Map[PluginName, RudderPluginDef],
    rudderFullVersion:    String
) extends PluginService {
  override def updateIndex(): IOResult[Option[RudderPackageService.PluginSettingsError]] = {
    rudderPackageService.update()
  }

  override def list(): IOResult[Chunk[Plugin]] = {
    // We need to merge existing plugins with remote ones. It's completely legit
    // to have purely local plugins, unknown from rudder-package cli.
    rudderPackageService
      .listAllPlugins()
      .map(_.map(mergePluginDef))
  }

  override def install(plugins: Chunk[PluginId]): IOResult[Unit] = {
    // install all plugins, rudder package already handles installed ones
    rudderPackageService.installPlugins(plugins.map(_.transformInto[String]))
  }

  override def remove(plugins: Chunk[PluginId]): IOResult[Unit] = {
    rudderPackageService.removePlugins(plugins.map(_.transformInto[String]))
  }

  override def updateStatus(status: PluginInstallStatus, plugins: Chunk[PluginId]): IOResult[Unit] = {
    rudderPackageService.changePluginInstallStatus(status, plugins.map(_.transformInto[String]))
  }

  private def unknownLicensee = Licensee("unknown")

  // Licensee can be the first value from licensed plugins, as it is supposed to be global
  // When there are no licenced plugin, for display purpose we fallback to "unknown"
  implicit def licensee: Licensee = {
    pluginDefs.values
      .flatMap(_.currentLicense)
      .headOption
      .map(_.licensee)
      .getOrElse(unknownLicensee)
  }

  /**
   * Used to complete rudder package [[LicenseInfo]] dates
   */
  private object defaultValues {
    implicit val softwareId: SoftwareId = SoftwareId("")
    implicit val minVersion: MinVersion = MinVersion("0.0.0-0.0.0")
    implicit val maxVersion: MaxVersion = MaxVersion("99.99.0-99.99.0")
    implicit val maxNodes:   MaxNodes   = MaxNodes(None)
  }

  /*
   * Get the list of locally loaded plugins and merge their def
   * with the provided one.
   */
  private def mergePluginDef(p: RudderPackagePlugin): Plugin = {
    implicit val rudderVersion: String = rudderFullVersion
    pluginDefs
      .get(PluginName("rudder-plugin-" + p.name)) // rudder package name does not have the prefix used in names
      .map { pluginDef =>
        implicit val statusDisabledReason: StatusDisabledReason = StatusDisabledReason(pluginDef.disabledReason)
        implicit val abiVersion:           AbiVersion           = AbiVersion(pluginDef.version.rudderAbi)
        implicit val pluginVersion:        PluginVersion        =
          PluginVersion(pluginDef.version.pluginVersion)

        // rudder package only provides license dates, the other fields come from the plugin license when there is one
        val license = pluginDef.currentLicense
        given softwareId: SoftwareId = license.map(_.softwareId).getOrElse(defaultValues.softwareId)
        given minVersion: MinVersion = license.map(_.minVersion).getOrElse(defaultValues.minVersion)
        given maxVersion: MaxVersion = license.map(_.maxVersion).getOrElse(defaultValues.maxVersion)
        given maxNodes:   MaxNodes   = license.map(_.maxNodes).getOrElse(defaultValues.maxNodes)

        p.transformInto[Plugin]
      }
      .getOrElse {
        // plugin only known from rudder package, ie not registered in the webapp:
        // - we need some defaults implicits for license fields
        // - we can parse version, or else return one that is different
        import defaultValues.*

        // we need to attempt to parse versions from latest available version
        val bothVersions   = p.latestVersion.flatMap(RudderPluginVersion.from)
        def defaultVersion = Version(0, PartType.Numeric(0), List.empty)
        implicit val abiVersion:           AbiVersion           =
          AbiVersion(bothVersions.map(_.rudderAbi).getOrElse(defaultVersion))
        implicit val pluginVersion:        PluginVersion        =
          PluginVersion(bothVersions.map(_.pluginVersion).getOrElse(defaultVersion))
        implicit val statusDisabledReason: StatusDisabledReason = StatusDisabledReason(None)

        p.transformInto[Plugin]
      }
  }
}
