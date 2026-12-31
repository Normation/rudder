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

package bootstrap.liftweb

import better.files.File.root
import bootstrap.liftweb.checks.earlyconfig.db.*
import bootstrap.liftweb.checks.earlyconfig.ldap.*
import bootstrap.liftweb.checks.endconfig.action.*
import bootstrap.liftweb.checks.endconfig.consistency.*
import bootstrap.liftweb.checks.endconfig.migration.*
import bootstrap.liftweb.checks.endconfig.onetimeinit.*
import bootstrap.liftweb.metrics.SystemInfoServiceImpl
import com.normation.appconfig.*
import com.normation.box.*
import com.normation.cfclerk.services.*
import com.normation.cfclerk.services.impl.*
import com.normation.cfclerk.xmlparsers.*
import com.normation.cfclerk.xmlwriters.*
import com.normation.errors.*
import com.normation.inventory.domain.*
import com.normation.inventory.ldap.core.*
import com.normation.inventory.ldap.provisioning.*
import com.normation.inventory.provisioning.fusion.*
import com.normation.inventory.services.core.*
import com.normation.inventory.services.provisioning.*
import com.normation.ldap.sdk.*
import com.normation.plugins.*
import com.normation.plugins.cli.RudderPackageCmdService
import com.normation.plugins.settings.*
import com.normation.rudder.Role
import com.normation.rudder.api.*
import com.normation.rudder.apidata.*
import com.normation.rudder.batch.*
import com.normation.rudder.campaigns.*
import com.normation.rudder.config.StatelessUserPropertyService
import com.normation.rudder.config.UserPropertyService
import com.normation.rudder.configuration.*
import com.normation.rudder.db.Doobie
import com.normation.rudder.domain.*
import com.normation.rudder.domain.logger.*
import com.normation.rudder.domain.nodes.NodeGroupId
import com.normation.rudder.domain.queries.*
import com.normation.rudder.domain.reports.NodeStatusReport
import com.normation.rudder.facts.nodes.*
import com.normation.rudder.git.GitConfigItemRepositoryWithoutModId
import com.normation.rudder.git.GitItemRepository
import com.normation.rudder.git.GitRepositoryProvider
import com.normation.rudder.git.GitRepositoryProviderImpl
import com.normation.rudder.git.GitRevisionProvider
import com.normation.rudder.hooks.RunNuCommand.SudoRun
import com.normation.rudder.hooks.RunNuCommand.SudoRun.*
import com.normation.rudder.inventory.DefaultProcessInventoryService
import com.normation.rudder.inventory.InventoryAgeLimits
import com.normation.rudder.inventory.InventoryFailedHook
import com.normation.rudder.inventory.InventoryFileWatcher
import com.normation.rudder.inventory.InventoryMover
import com.normation.rudder.inventory.InventoryProcessor
import com.normation.rudder.inventory.NodeFactInventorySaver
import com.normation.rudder.inventory.PostCommitInventoryHooks
import com.normation.rudder.inventory.ProcessFile
import com.normation.rudder.metrics.*
import com.normation.rudder.ncf
import com.normation.rudder.ncf.*
import com.normation.rudder.ncf.ParameterType.PlugableParameterTypeService
import com.normation.rudder.ncf.eventlogs.EditorTechniqueXmlSerialisationImpl
import com.normation.rudder.ncf.eventlogs.EditorTechniqueXmlUnserialisationImpl
import com.normation.rudder.ncf.yaml.YamlTechniqueSerializer
import com.normation.rudder.properties.*
import com.normation.rudder.reports.*
import com.normation.rudder.reports.execution.*
import com.normation.rudder.repository.*
import com.normation.rudder.repository.jdbc.*
import com.normation.rudder.repository.ldap.*
import com.normation.rudder.repository.xml.*
import com.normation.rudder.rest.*
import com.normation.rudder.rest.data.ApiAccountMapping
import com.normation.rudder.rest.internal.{EventLogService as RestEventLogService, *}
import com.normation.rudder.rest.lift.*
import com.normation.rudder.rule.category.*
import com.normation.rudder.score.*
import com.normation.rudder.services.*
import com.normation.rudder.services.eventlog.*
import com.normation.rudder.services.eventlog.EventLogService as EventLogCoreService
import com.normation.rudder.services.healthcheck.*
import com.normation.rudder.services.marshalling.*
import com.normation.rudder.services.modification.*
import com.normation.rudder.services.nodes.*
import com.normation.rudder.services.nodes.history.impl.*
import com.normation.rudder.services.policies.*
import com.normation.rudder.services.policies.fetchinfo.*
import com.normation.rudder.services.policies.nodeconfig.*
import com.normation.rudder.services.policies.write.*
import com.normation.rudder.services.queries.*
import com.normation.rudder.services.quicksearch.FullQuickSearchService
import com.normation.rudder.services.reports.*
import com.normation.rudder.services.servers.*
import com.normation.rudder.services.system.*
import com.normation.rudder.services.user.*
import com.normation.rudder.services.workflows.*
import com.normation.rudder.tenants.*
import com.normation.rudder.users.*
import com.normation.rudder.web.StaticResourceRewrite
import com.normation.rudder.web.components.administration.PolicyBackup
import com.normation.rudder.web.components.administration.RudderCompanyAccount
import com.normation.rudder.web.model.*
import com.normation.rudder.web.services.*
import com.normation.templates.FastparsePolicyTemplateService
import com.normation.templates.FillTemplatesService
import com.normation.templates.PolicyTemplateEngine
import com.normation.templates.PolicyTemplateService
import com.normation.templates.StringTemplatePolicyTemplateService
import com.normation.utils.CronParser.*
import com.normation.utils.StringUuidGenerator
import com.normation.utils.StringUuidGeneratorImpl
import com.normation.zio.*
import com.typesafe.config.Config
import com.typesafe.config.ConfigException
import com.typesafe.config.ConfigFactory
import com.unboundid.ldap.sdk.DN
import com.unboundid.ldap.sdk.RDN
import cron4s.CronExpr
import java.io.File
import java.nio.file.attribute.PosixFilePermission
import java.security.Security
import java.util.concurrent.TimeUnit
import net.liftweb.common.*
import org.apache.commons.io.FileUtils
import org.bouncycastle.jce.provider.BouncyCastleProvider
import org.joda.time.DateTimeZone
import scala.collection.mutable.Buffer
import scala.concurrent.duration.FiniteDuration
import scala.util.Try
import zio.{Scheduler as _, System as _, *}
import zio.syntax.*

object RUDDER_CHARSET {
  import java.nio.charset.StandardCharsets
  def name  = "UTF-8"
  def value = StandardCharsets.UTF_8
}

/**
 * Define a resource for configuration.
 * For now, config properties can only be loaded from either
 * a file in the classpath, or a file in the file system.
 */
sealed trait ConfigResource                      extends Any
final case class ClassPathResource(name: String) extends AnyVal with ConfigResource
final case class FileSystemResource(file: File)  extends AnyVal with ConfigResource

/**
 * User defined configuration variable
 * (from properties file or alike)
 */
object RudderProperties {

  // extension used in overriding files. Syntax is chosen by typesafe-config from the extension:
  // `.properties` is java properties, `.json` is JSON, `.conf` is HOCON.
  // We used to (<9.1.5) have `.prop` and `.config`, they were used for properties and do not work for HOCON.
  val configFileExtensions: Set[String] = Set("properties", "prop", "config", "conf", "json")

  // by default, used and configured to /opt/rudder/etc/rudder-web.properties
  val JVM_CONFIG_FILE_KEY = "rudder.configFile"

  // We have config overrides in a directory whose named is based on JVM_CONFIG_FILE_KEY
  // if defined, with a ".d" after it. It can be overridden with that key.
  // File in dir are sorted by name and the latter override the former.
  // Default: ${JVM_CONFIG_FILE_KEY}.d
  val JVM_CONFIG_DIR_KEY = "rudder.configDir"

  val DEFAULT_CONFIG_FILE_NAME = "configuration.properties"

  // Set security provider with bouncy castle one
  Security.addProvider(new BouncyCastleProvider())

  /**
   * Where to go to look for properties
   */
  val (configResource, overrideDir) = java.lang.System.getProperty(JVM_CONFIG_FILE_KEY) match {
    case null | "" => // use default location in classpath
      ApplicationLogger.info(s"JVM property -D${JVM_CONFIG_FILE_KEY} is not defined, use configuration file in classpath")
      (ClassPathResource(DEFAULT_CONFIG_FILE_NAME), None)

    case x => // so, it should be a full path, check it
      val config = new File(x)
      if (config.exists && config.canRead) {
        ApplicationLogger.info(
          s"Rudder application parameters are read from file defined by JVM property -D${JVM_CONFIG_FILE_KEY}: ${config.getPath}"
        )
        val configFile = FileSystemResource(config)

        val overrideDir = System.getProperty(JVM_CONFIG_DIR_KEY) match {
          case null | "" =>
            val path = configFile.file.getPath + ".d"
            ApplicationLogger.info(
              s"-> files for overriding configuration parameters are read from directory ${path} (that path can be overridden with JVM property -D${JVM_CONFIG_DIR_KEY})"
            )
            Some(path)
          case path      =>
            val d = better.files.File(path)
            if (d.exists) {
              if (d.isDirectory) {
                Some(d.pathAsString)
              } else {
                ApplicationLogger.warn(
                  s"JVM property -D${JVM_CONFIG_DIR_KEY} is defined to '${d.pathAsString}' which is not a directory: ignoring directory for overriding configurations"
                )
                None
              }
            } else {
              // we will create it
              Some(d.pathAsString)
            }
        }
        (configFile, overrideDir)
      } else {
        ApplicationLogger.error(
          s"Can not find configuration file specified by JVM property '${JVM_CONFIG_FILE_KEY}': '${config.getPath}' ; abort"
        )
        throw new jakarta.servlet.UnavailableException(s"Configuration file not found: ${config.getPath}")
      }
  }

  // Sorting is done here for meaningful debug log, but we need to reverse it
  // because in typesafe Config, we have "withDefault" (ie the opposite of overrides)
  val overrideConfigs: List[FileSystemResource] = overrideDir match {
    case None       => // no additional config to add
      Nil
    case Some(path) =>
      val d = better.files.File(path)
      try {
        d.createDirectoryIfNotExists(true)
        d.setPermissions(Set(PosixFilePermission.OWNER_READ, PosixFilePermission.OWNER_WRITE, PosixFilePermission.OWNER_EXECUTE))
      } catch {
        case ex: Exception =>
          ApplicationLogger.error(
            s"The configuration directory '${d.pathAsString}' for overriding file config can't be created: ${ex.getMessage}"
          )
      }
      val overrides = d.children.collect {
        case f if (configFileExtensions.contains(f.extension(includeDot = false, includeAll = false).getOrElse(""))) =>
          FileSystemResource(f.toJava)
      }.toList.sortBy(_.file.getPath)
      ApplicationLogger.debug(
        s"Overriding configuration files in '${d.pathAsString}': ${overrides.map(_.file.getName).mkString(", ")}"
      )
      overrides
  }

  // some value used as defaults for migration
  val migrationConfig: String = {
    s"""rudder.batch.reportscleaner.compliancelevels.delete.TTL=15
    """
  }

  // the Config lib does not define overriding but fallback, so we are starting with the directory, sorted last first
  // then default file, then migration things.
  val empty: Config = ConfigFactory.empty()

  val config: Config = {
    (
      (overrideConfigs.reverse :+ configResource)
        .foldLeft(ConfigFactory.empty()) {
          case (current, fallback) =>
            ApplicationLogger.debug(s"loading configuration from " + fallback)
            val conf = fallback match {
              case ClassPathResource(name)  => ConfigFactory.load(name)
              case FileSystemResource(file) => ConfigFactory.load(ConfigFactory.parseFile(file))
            }
            current.withFallback(conf)
        }
      )
      .withFallback(ConfigFactory.parseString(migrationConfig))
  }

  if (ApplicationLogger.isDebugEnabled) {
    // if override Dir is non empty, add the resolved config file with debug info in it
    overrideDir.foreach { d =>
      val dest = better.files.File(d) / "rudder-web.properties-resolved-debug"
      ApplicationLogger.debug(s"Writing resolved configuration file to ${dest.pathAsString}")
      import java.nio.file.attribute.PosixFilePermission.*
      try {
        dest.writeText(config.root().render()).setPermissions(Set(OWNER_READ))
      } catch {
        case ex: Exception =>
          ApplicationLogger.error(
            s"The debug file for configuration resolution '${dest.pathAsString}' can't be created: ${ex.getClass.getName}: ${ex.getMessage}"
          )
      }
    }
  }

  def splitProperty(s: String): List[String] = {
    s.split(",").toList.flatMap { s =>
      s.trim match {
        case "" => None
        case x  => Some(x)
      }
    }
  }

}

object RudderParsedProperties {
  import RudderConfigInit.*
  import RudderProperties.config

  val logger = ApplicationLogger.Properties

  // set the file location that contains mime info. The JDK reads it as a file, so the resource must not be in a jar;
  // toURI decodes the path, URL.getPath keeps it percent-encoded
  java.lang.System
    .setProperty(
      "content.types.user.table",
      this.getClass.getClassLoader.getResource("content-types.properties").toURI.getPath
    )

  //
  // Public properties
  // Here, we define static nouns for all theses properties
  //

  val filteredPasswords: Buffer[String] = scala.collection.mutable.Buffer[String]()

  def logRudderParsedProperties(): Unit = {
    import scala.jdk.CollectionConverters.*
    val config = RudderProperties.config
    if (ApplicationLogger.isInfoEnabled) {
      // sort properties by key name
      val properties = config.entrySet.asScala.toSeq.sortBy(_.getKey).flatMap { x =>
        // the log line: registered property: property_name=property_value
        if (hiddenRegisteredProperties.contains(x.getKey)) None
        else {
          Some(
            s"registered property: ${x.getKey}=${if (filteredPasswords.contains(x.getKey)) "**********" else x.getValue.render}"
          )
        }
      }
      ApplicationLogger.info("List of registered properties:")
      properties.foreach(p => ApplicationLogger.info(p))
      ApplicationLogger.info("Plugin's license directory: '/opt/rudder/etc/plugins/licenses/'")
    }
  }

  // the LDAP password used for authentication is not used here, but should not appear nonetheless
  filteredPasswords += "rudder.auth.ldap.connection.bind.password"
  // filter the fallback admin password
  filteredPasswords += "rudder.auth.admin.password"

  // list of configuration properties that we want to totally hide
  val hiddenRegisteredProperties: Buffer[String] = scala.collection.mutable.Buffer[String]()
  hiddenRegisteredProperties += "rudder.dir.licensesFolder"

  // auth backend is init too late to have a chance to hide its values, which is a bit sad.
  // We still need to make invisible all oauth/oidc client secret
  hiddenRegisteredProperties ++= {
    import scala.jdk.CollectionConverters.*
    config
      .entrySet()
      .asScala
      .map(_.getKey)
      .filter(s => s.startsWith("rudder.auth.oauth2.provider") && s.endsWith("client.secret"))
  }
  // other values

  val LDAP_HOST:   String = config.getString("ldap.host")
  val LDAP_PORT:   Int    = config.getInt("ldap.port")
  val LDAP_AUTHDN: String = config.getString("ldap.authdn")
  val LDAP_AUTHPW: String = config.getString("ldap.authpw");
  filteredPasswords += "ldap.authpw"

  // Define the increased minimum pool size following https://issues.rudder.io/issues/25892
  // 7 was tested in our load server (10k nodes, 7 load-test for node property change in parallel) and should
  // be enough even for big environments. More connection has a negative impact on startup time.
  val MIN_LDAP_MAX_POOL_SIZE = 7
  val LDAP_MAX_POOL_SIZE:                     Int      = {
    try {
      val poolSize = config.getInt("ldap.maxPoolSize")
      if (poolSize < MIN_LDAP_MAX_POOL_SIZE) {
        ApplicationLogger.warn(
          s"Property 'ldap.maxPoolSize' value is below ${MIN_LDAP_MAX_POOL_SIZE}, setting value to ${MIN_LDAP_MAX_POOL_SIZE} connections. see https://issues.rudder.io/issues/25892"
        )
        MIN_LDAP_MAX_POOL_SIZE
      } else {
        poolSize
      }

    } catch {
      case _: ConfigException =>
        ApplicationLogger.info(
          s"Property 'ldap.maxPoolSize' is missing or empty in rudder.configFile. Default to ${MIN_LDAP_MAX_POOL_SIZE} connections."
        )
        MIN_LDAP_MAX_POOL_SIZE
    }
  }
  val LDAP_MINIMUM_AVAILABLE_CONNECTION_GOAL: Int      = {
    try {
      val min = config.getInt("ldap.minimumAvailableConnectionGoal")
      if (min < 1) {
        ApplicationLogger.warn(
          "Property 'ldap.minimumAvailableConnectionGoal' value is below 1, setting value to 1"
        )
        1
      } else {
        min
      }
    } catch {
      case _: ConfigException =>
        ApplicationLogger.info(
          "Property 'ldap.minimumAvailableConnectionGoal' is missing or empty in rudder.configFile. Default to 2 always alive connections."
        )
        2
    }
  }
  val LDAP_CREATE_IF_NECESSARY:               Boolean  = {
    try {
      config.getBoolean("ldap.createIfNecessary")
    } catch {
      case ex: ConfigException =>
        ApplicationLogger.info(
          "Property 'ldap.createIfNecessary' is missing or empty in rudder.configFile. Default to true."
        )
        true
    }
  }
  val LDAP_MAX_WAIT_TIME:                     Duration = {
    try {
      val age = config.getString("ldap.maxWaitTime")
      Duration.fromScala(scala.concurrent.duration.Duration.apply(age))
    } catch {
      case _: Exception =>
        ApplicationLogger.info(
          "Property 'ldap.maxWaitTime' is missing or empty in rudder.configFile. Default to 30 seconds."
        )
        30.seconds
    }
  }
  val LDAP_MAX_CONNECTION_AGE:                Duration = {
    try {
      val age = config.getString("ldap.maxConnectionAge")
      Duration.fromScala(scala.concurrent.duration.Duration.apply(age))
    } catch {
      case _: ConfigException =>
        ApplicationLogger.info(
          "Property 'ldap.maxConnectionAge' is missing or empty in rudder.configFile. Default to 3O minutes."
        )
        30.minutes
    }
  }
  val LDAP_MIN_DISCONNECT_INTERVAL:           Duration = {
    try {
      val age = config.getString("ldap.minDisconnectInterval")
      Duration.fromScala(scala.concurrent.duration.Duration.apply(age))
    } catch {
      case _: ConfigException =>
        ApplicationLogger.info(
          "Property 'ldap.minDisconnectInterval' is missing or empty in rudder.configFile. Default to 5 seconds."
        )
        5.seconds
    }
  }

  val LDAP_CACHE_NODE_INFO_MIN_INTERVAL: Duration       = {
    val x = {
      try {
        config.getInt("ldap.nodeinfo.cache.min.interval")
      } catch {
        case ex: ConfigException =>
          ApplicationLogger.debug(
            "Property 'ldap.nodeinfo.cache.min.interval' is absent or empty in rudder.configFile. Default to 100 ms."
          )
          100
      }
    }
    if (x < 0) { // 0 is ok, it means "always check"
      100.millis
    } else {
      x.millis
    }
  }
  val RUDDER_DIR_BACKUP:                 Option[String] = {
    try {
      config.getString("rudder.dir.backup").trim match {
        case ""    => None
        case value => Some(value)
      }
    } catch {
      case ex: ConfigException => None
    }
  }
  val RUDDER_DIR_DEPENDENCIES:           String         = config.getString("rudder.dir.dependencies")
  val RUDDER_DIR_LOCK:                   String         = config.getString("rudder.dir.lock") // TODO no more used ?
  val RUDDER_DIR_SHARED_FILES_FOLDER:    String         = config.getString("rudder.dir.shared.files.folder")
  val RUDDER_SERVER_UPLOAD_MAX_SIZE:     Long           = {
    try {
      config.getBytes("rudder.server.upload.maxSize").longValue()
    } catch {
      case ex: ConfigException =>
        ApplicationLogger.debug(
          "Property 'rudder.server.upload.maxSize' is absent or malformed in rudder.configFile. Default to 8MiB."
        )
        8 * 1024 * 1024L
    }
  }
  val RUDDER_WEBDAV_USER:                String         = config.getString("rudder.webdav.user")
  val RUDDER_WEBDAV_PASSWORD:            String         = config.getString("rudder.webdav.password");
  filteredPasswords += "rudder.webdav.password"
  val CFENGINE_POLICY_DISTRIBUTION_PORT: Int            = {
    try {
      config.getInt("rudder.policy.distribution.port.cfengine")
    } catch {
      case ex: ConfigException =>
        try {
          config.getInt("rudder.community.port") // for compat
        } catch {
          case ex: ConfigException =>
            ApplicationLogger.info(
              "Property 'rudder.policy.distribution.port.cfengine' is absent or empty in Rudder configuration file. Default to 5309"
            )
            5309
        }
    }
  }
  val HTTPS_POLICY_DISTRIBUTION_PORT:    Int            = {
    try {
      config.getInt("rudder.policy.distribution.port.https")
    } catch {
      case ex: ConfigException =>
        ApplicationLogger.info(
          "Property 'rudder.policy.distribution.port.https' is absent or empty in Rudder configuration file. Default to 443"
        )
        443
    }
  }

  val RUDDER_SERVER_CERTIFICATE_CONFIG: PolicyServerCertificateConfig = {
    val certValidation = {
      try {
        config.getBoolean("rudder.server.certificate.validation")
      } catch {
        case _: ConfigException => false
      }
    }
    val httpsOnly      = {
      try {
        config.getBoolean("rudder.server.certificate.httpsOnly")
      } catch {
        case _: ConfigException => false
      }
    }
    val CAPath         = {
      try {
        config.getString("rudder.server.certificate.ca.path")
      } catch {
        case _: ConfigException => ""
      }
    }
    val CApem          = {
      if (CAPath.isEmpty) { "" }
      else {
        try {
          better.files.File(CAPath).contentAsString()
        } catch {
          case ex: Exception => {
            ApplicationLogger.error(
              s"Could not open CA path ${CAPath}: ${ex.getMessage}"
            )
            ""
          }
        }
      }
    }

    PolicyServerCertificateConfig(
      try {
        config
          .getString("rudder.server.certificate.additionalKeyHash")
          .split(";")
          .collect { case s if (s.strip().nonEmpty) => s.strip() }
          .toList
      } catch {
        case ex: ConfigException =>
          println(ex.getMessage)
          Nil
      },
      CApem,
      if (certValidation & !httpsOnly) {
        ApplicationLogger.error(
          "Property 'rudder.server.certificate.validation' is set to true, but httpsOnly is false. This is unsupported, disabling."
        )
        false
      } else { certValidation },
      httpsOnly
    )
  }

  val POSTGRESQL_IS_LOCAL: Boolean = {
    try {
      config.getBoolean("rudder.postgresql.local")
    } catch {
      case ex: ConfigException => true
    }
  }

  val RUDDER_JDBC_DRIVER:        String = config.getString("rudder.jdbc.driver")
  val RUDDER_JDBC_URL:           String = config.getString("rudder.jdbc.url")
  val RUDDER_JDBC_USERNAME:      String = config.getString("rudder.jdbc.username")
  val RUDDER_JDBC_PASSWORD:      String = config.getString("rudder.jdbc.password");
  filteredPasswords += "rudder.jdbc.password"
  val RUDDER_JDBC_MAX_POOL_SIZE: Int    = config.getInt("rudder.jdbc.maxPoolSize")

  val RUDDER_JDBC_BATCH_MAX_SIZE: Int = {
    val x = {
      try {
        config.getInt("rudder.jdbc.batch.max.size")
      } catch {
        case ex: ConfigException =>
          ApplicationLogger.debug(
            "Property 'rudder.jdbc.batch.max.size' is absent or empty in rudder.configFile. Default to 500."
          )
          500
      }
    }
    if (x < 0) { // 0 is ok, it means "always check"
      500
    } else {
      x
    }
  }

  /*
   * Directive schedule event generation bounds: at each policy generation, schedule
   * events are generated to cover the horizon, but always at least min events (so that
   * infrequent schedules keep working long without regeneration) and at most max events
   * (so that frequent schedules don't bloat policies).
   */
  private def positiveIntProp(name: String, default: Int): Int = {
    val x = {
      try {
        config.getInt(name)
      } catch {
        case ex: ConfigException =>
          ApplicationLogger.debug(s"Property '${name}' is absent or empty in rudder.configFile. Default to ${default}.")
          default
      }
    }
    if (x <= 0) default else x
  }

  val LDAP_SOFTWARE_BY_NODE_BATCH_SIZE: Int = positiveIntProp("ldap.softwareByNode.batch.size", 50)

  val RUDDER_DIRECTIVE_SCHEDULE_HORIZON_DAYS: Int = positiveIntProp("rudder.directive.schedule.event.horizon.days", 30)
  val RUDDER_DIRECTIVE_SCHEDULE_MIN_EVENTS:   Int = positiveIntProp("rudder.directive.schedule.event.min", 3)
  val RUDDER_DIRECTIVE_SCHEDULE_MAX_EVENTS:   Int = positiveIntProp("rudder.directive.schedule.event.max", 100)

  // `connectionTimeout` is the time hikari wait when there is no connection available or base down before telling
  // upward that there is no connection. It makes Rudder slow, and we prefer to be notified quickly that it was
  // impossible to get a connection. Must be >=250ms. Rudder knows how to handle that gracefully.
  val MIN_JDBC_GET_CONNECTION_TIMEOUT = 250.millis
  val JDBC_GET_CONNECTION_TIMEOUT: Duration = {
    try {
      val age = config.getString("rudder.jdbc.getConnectionTimeout")
      val a   = Duration.fromScala(scala.concurrent.duration.Duration.apply(age))
      if (a.toMillis < MIN_JDBC_GET_CONNECTION_TIMEOUT.toMillis) {
        ApplicationLogger.info(
          s"Property 'rudder.jdbc.getConnectionTimeout' must be greater than ${MIN_JDBC_GET_CONNECTION_TIMEOUT.toMillis} ms in rudder.configFile. Default to ${MIN_JDBC_GET_CONNECTION_TIMEOUT.toMillis} ms."
        )
        MIN_JDBC_GET_CONNECTION_TIMEOUT
      } else {
        a
      }
    } catch {
      case _: ConfigException =>
        ApplicationLogger.info(
          s"Property 'rudder.jdbc.getConnectionTimeout' is missing or empty in rudder.configFile. Default to ${MIN_JDBC_GET_CONNECTION_TIMEOUT.toMillis} ms."
        )
        MIN_JDBC_GET_CONNECTION_TIMEOUT
    }
  }

  val RUDDER_GIT_GC: Option[CronExpr] = (
    try {
      config.getString("rudder.git.gc")
    } catch {
      // missing key, perhaps due to migration, use default
      case ex: Exception => {
        val default = "0 42 3 * * ?"
        logger.info(s"`rudder.git.gc` property is absent, using default schedule: ${default}")
        default
      }
    }
  ).toOptCron match {
    case Left(err)  =>
      logger.error(s"Error when parsing cron for 'rudder.git.gc', it will be disabled: ${err.fullMsg}")
      None
    case Right(opt) => opt
  }

  val RUDDER_POLICY_TEMPLATE_ENGINE: PolicyTemplateEngine = {
    try {
      PolicyTemplateEngine.parse(config.getString("rudder.policy.template.engine")) match {
        case Right(engine) => engine
        case Left(err)     =>
          logger.warn(
            s"Ignoring invalid value for property 'rudder.policy.template.engine': ${err.fullMsg}. " +
            s"Defaulting to '${PolicyTemplateEngine.default.entryName}'"
          )
          PolicyTemplateEngine.default
      }
    } catch {
      // missing key: this is an optional property, use default without a log
      case ex: Exception => PolicyTemplateEngine.default
    }
  }

  val RUDDER_INVENTORIES_CLEAN_CRON: Option[CronExpr] = (
    try {
      config.getString("rudder.inventories.cleanup.old.files.cron")
    } catch {
      // missing key, perhaps due to migration, use default
      case ex: Exception => {
        val default = "0 32 3 * * ?"
        logger.info(s"`rudder.inventories.cleanup.old.files.cron` property is absent, using default schedule: ${default}")
        default
      }
    }
  ).toOptCron match {
    case Left(err)  =>
      logger.error(
        s"Error when parsing cron for 'rudder.inventories.cleanup.old.files.cron', it will be disabled: ${err.fullMsg}"
      )
      None
    case Right(opt) => opt
  }

  val RUDDER_INVENTORIES_CLEAN_AGE: Duration = {
    try {
      val age = config.getString("rudder.inventories.cleanup.old.files.age")
      Duration.fromScala(scala.concurrent.duration.Duration.apply(age))
    } catch {
      case ex: Exception => 30.days
    }
  }

  val RUDDER_LATEST_CHANGES_CACHE_DELAY: Duration = {
    try {
      val delay = config.getString("rudder.latest.changes.cache.delay")
      Duration.fromScala(scala.concurrent.duration.Duration.apply(delay))
    } catch {
      case ex: Exception => 1.minute
    }
  }

  /*
   * Root directory for git config-repo et fact-repo.
   * We should homogeneize naming here, ie s/rudder.dir.gitRoot/rudder.dir.gitRootConfigRepo/
   */
  val RUDDER_GIT_ROOT_CONFIG_REPO: String = config.getString("rudder.dir.gitRoot")
  val RUDDER_GIT_ROOT_FACT_REPO:   String = {
    try {
      config.getString("rudder.dir.gitRootFactRepo")
    } catch {
      case ex: Exception => "/var/rudder/fact-repository"
    }
  }

  val RUDDER_GIT_FACT_WRITE_NODES:  Boolean = {
    try {
      config.getBoolean("rudder.facts.repo.writeNodeState")
    } catch {
      case ex: Exception => false
    }
  }
  val RUDDER_GIT_FACT_COMMIT_NODES: Boolean = {
    try {
      config.getBoolean("rudder.facts.repo.historizeNodeChange")
    } catch {
      case ex: Exception => false
    }
  }

  // control the bulk load of node facts from LDAP. Default to true; fasle revert to the
  // pre-9.1.5 behavior.
  val RUDDER_NODEFACTS_BULK_LOAD_AT_BOOT: Boolean = {
    try {
      config.getBoolean(LdapNodeFactStorage.bulkLoadAtBootProperty)
    } catch {
      case ex: Exception => true
    }
  }

  val RUDDER_DIR_TECHNIQUES:                        String = RUDDER_GIT_ROOT_CONFIG_REPO + "/techniques"
  val RUDDER_BATCH_DYNGROUP_UPDATEINTERVAL:         Int    = config.getInt("rudder.batch.dyngroup.updateInterval") // in minutes
  val RUDDER_BATCH_TECHNIQUELIBRARY_UPDATEINTERVAL: Int    =
    config.getInt("rudder.batch.techniqueLibrary.updateInterval") // in minutes
  val RUDDER_BATCH_REPORTSCLEANER_ARCHIVE_TTL: Int =
    config.getInt("rudder.batch.reportscleaner.archive.TTL") // AutomaticReportsCleaning.defaultArchiveTTL
  val RUDDER_BATCH_REPORTSCLEANER_DELETE_TTL: Int =
    config.getInt("rudder.batch.reportscleaner.delete.TTL") // AutomaticReportsCleaning.defaultDeleteTTL
  val RUDDER_BATCH_REPORTSCLEANER_COMPLIANCE_DELETE_TTL: Int =
    config.getInt("rudder.batch.reportscleaner.compliancelevels.delete.TTL") // AutomaticReportsCleaning.defaultDeleteTTL
  val RUDDER_BATCH_REPORTSCLEANER_LOG_DELETE_TTL: String = {
    (Try {
      config.getString("rudder.batch.reportsCleaner.deleteLogReport.TTL")
    } orElse Try {
      config.getString("rudder.batch.reportscleaner.deleteReportLog.TTL")
    }.map { res =>
      ApplicationLogger.warn(
        "Config property 'rudder.batch.reportscleaner.deleteReportLog.TTL' is deprecated, please rename it to 'rudder.batch.reportsCleaner.deleteLogReport.TTL'"
      )
      res
    }).getOrElse("2x")
  }
  val RUDDER_BATCH_REPORTSCLEANER_FREQUENCY:      String =
    config.getString("rudder.batch.reportscleaner.frequency") // AutomaticReportsCleaning.defaultDay
  val RUDDER_BATCH_DATABASECLEANER_RUNTIME_HOUR: Int =
    config.getInt("rudder.batch.databasecleaner.runtime.hour") // AutomaticReportsCleaning.defaultHour
  val RUDDER_BATCH_DATABASECLEANER_RUNTIME_MINUTE: Int =
    config.getInt("rudder.batch.databasecleaner.runtime.minute") // AutomaticReportsCleaning.defaultMinute
  val RUDDER_BATCH_DATABASECLEANER_RUNTIME_DAY: String = config.getString("rudder.batch.databasecleaner.runtime.day") // "sunday"
  val RUDDER_BATCH_REPORTS_LOGINTERVAL:         Int    = config.getInt("rudder.batch.reports.logInterval")            // 1 //one minute
  val RUDDER_TECHNIQUELIBRARY_GIT_REFS_PATH = "refs/heads/master"
  // THIS ONE IS STILL USED FOR USERS USING GIT REPLICATION
  val RUDDER_AUTOARCHIVEITEMS: Boolean = config.getBoolean("rudder.autoArchiveItems") // true

  val RUDDER_REPORTS_EXECUTION_INTERVAL: java.time.Duration =
    config.getInt("rudder.batch.storeAgentRunTimes.updateInterval").seconds

  val HISTORY_INVENTORIES_ROOTDIR: String = config.getString("history.inventories.rootdir")

  val RUDDER_DEBUG_NODE_CONFIGURATION_PATH: String = config.getString("rudder.debug.nodeconfiguration.path")

  val RUDDER_BATCH_PURGE_DELETED_INVENTORIES: Int = {
    try {
      config.getInt("rudder.batch.purge.inventories.delete.TTL")
    } catch {
      case ex: ConfigException =>
        ApplicationLogger.info(
          "Property 'rudder.batch.purge.inventories.delete.TTL' is absent or empty in rudder.configFile. Default to 7 days."
        )
        7
    }
  }

  /*
   * Cost parameters of password hashes: every one of them makes the hashes we create weaker when
   * set too low, and some values are plainly refused by BouncyCastle (a `p=0` argon2 parallelism
   * makes it throw when hashing). A value below the minimum is way more likely to be a
   * configuration mistake (a unit confusion, a value copied from a test setup) than a deliberate
   * choice, so keep the default and tell the user, like for a missing value.
   */
  private def passwordCostParam(property: String, defaultValue: Int, minimumValue: Int, unit: String = ""): Int = {
    val u = if (unit.isEmpty) "" else s" ${unit}"
    try {
      val value = config.getInt(property)
      if (value < minimumValue) {
        ApplicationLogger.warn(
          s"Property '${property}' is configured to ${value}${u}, which is lower than the minimum secure value of ${minimumValue}${u}. Using the default value instead: ${defaultValue}${u}."
        )
        defaultValue
      } else value
    } catch {
      // an empty or non-numeric value is a configuration mistake, like a value below the minimum
      case _: ConfigException.WrongType =>
        ApplicationLogger.warn(
          s"Property '${property}' is empty or is not an integer in rudder.configFile. Using the default value instead: ${defaultValue}${u}."
        )
        defaultValue
      case _: ConfigException =>
        ApplicationLogger.info(
          s"Property '${property}' is absent in rudder.configFile. Using the default value: ${defaultValue}${u}."
        )
        defaultValue
    }
  }

  val RUDDER_BCRYPT_COST: Int = passwordCostParam(
    "rudder.bcrypt.cost",
    PasswordEncoderType.BCRYPT.defaultCost,
    PasswordEncoderType.BCRYPT.minimumCost
  )

  val RUDDER_ARGON2_MEMORY: Argon2Memory = Argon2Memory(
    passwordCostParam(
      "rudder.argon2.memory",
      PasswordEncoderType.ARGON2ID.defaultMemory.toInt,
      PasswordEncoderType.ARGON2ID.minimumMemory.toInt,
      "KiB"
    )
  )

  val RUDDER_ARGON2_ITERATIONS: Argon2Iterations = Argon2Iterations(
    passwordCostParam(
      "rudder.argon2.iterations",
      PasswordEncoderType.ARGON2ID.defaultIterations.toInt,
      PasswordEncoderType.ARGON2ID.minimumIterations.toInt
    )
  )

  val RUDDER_ARGON2_PARALLELISM: Argon2Parallelism = Argon2Parallelism(
    passwordCostParam(
      "rudder.argon2.parallelism",
      PasswordEncoderType.ARGON2ID.defaultParallelism.toInt,
      PasswordEncoderType.ARGON2ID.minimumParallelism.toInt
    )
  )

  val RUDDER_ARGON2_PARAMS = Argon2EncoderParams(
    RUDDER_ARGON2_MEMORY,
    RUDDER_ARGON2_ITERATIONS,
    RUDDER_ARGON2_PARALLELISM
  )

  val RUDDER_BATCH_PURGE_DELETED_INVENTORIES_INTERVAL: Int = {
    try {
      config.getInt("rudder.batch.purge.inventories.delete.interval")
    } catch {
      case ex: ConfigException =>
        ApplicationLogger.info(
          "Property 'rudder.batch.purge.inventories.delete.interval' is absent or empty in rudder.configFile. Default to 24 hours."
        )
        24
    }
  }

  val RUDDER_BATCH_DELETE_SOFTWARE_INTERVAL: Int = {
    try {
      config.getInt("rudder.batch.delete.software.interval")
    } catch {
      case ex: ConfigException =>
        ApplicationLogger.info(
          "Property 'rudder.batch.delete.software.interval' is absent or empty in rudder.configFile. Default to 24 hours."
        )
        24
    }
  }

  val RUDDER_BATCH_CHECK_NODE_CACHE_INTERVAL: Duration = {
    try {
      Duration.fromScala(scala.concurrent.duration.Duration(config.getString("rudder.batch.check.node.cache.interval")))
    } catch {
      case ex: Exception =>
        ApplicationLogger.info(
          "Property 'rudder.batch.check.node.cache.interval' is absent or empty in rudder.configFile. Default to '15 s'."
        )
        Duration(15, TimeUnit.SECONDS)
    }
  }
  val RUDDER_GROUP_OWNER_CONFIG_REPO:         String   = {
    try {
      config.getString("rudder.config.repo.new.file.group.owner")
    } catch {
      case ex: Exception =>
        ApplicationLogger.info(
          "Property 'rudder.config.repo.new.file.group.owner' is absent or empty in rudder.configFile. Default to 'rudder'."
        )
        "rudder"
    }
  }

  val RUDDER_RELAY_API: String = config.getString("rudder.server.relay.api")

  val RUDDER_SERVER_HSTS: Boolean = {
    try {
      config.getBoolean("rudder.server.hsts")
    } catch {
      // by default, if property is missing
      case ex: ConfigException => false
    }
  }

  val RUDDER_SERVER_HSTS_SUBDOMAINS: Boolean = {
    try {
      config.getBoolean("rudder.server.hstsIncludeSubDomains")
    } catch {
      // by default, if property is missing
      case ex: ConfigException => false
    }
  }

  val RUDDER_RELAY_RELOAD: String = {
    try {
      config.getString("rudder.relayd.reload")
    } catch {
      // by default, if property is missing
      case ex: ConfigException => "/opt/rudder/bin/rudder relay reload -p"
    }
  }

  // The base directory for hooks. I'm not sure it needs to be configurable
  // as we only use it in generation.
  val HOOKS_D                     = "/opt/rudder/etc/hooks.d"
  val UPDATED_NODE_IDS_PATH       = "/var/rudder/policy-generation-info/last-updated-nodeids"
  val GENERATION_FAILURE_MSG_PATH = "/var/rudder/policy-generation-info/last-failure-message"
  /*
   * This is a parameter for compatibility mode for Rudder 5.0.
   * It should be removed in 5.1 and up.
   */
  val UPDATED_NODE_IDS_COMPABILITY: Option[Boolean] = {
    try {
      Some(config.getBoolean("rudder.hooks.policy-generation-finished.nodeids.compability"))
    } catch {
      case ex: ConfigException => None
    }
  }

  val HOOKS_IGNORE_SUFFIXES: List[String] = RudderProperties.splitProperty(config.getString("rudder.hooks.ignore-suffixes"))

  val logentries                  = "logentries.xml"
  val prettyPrinter               = new RudderPrettyPrinter(Int.MaxValue, 2)
  val userLibraryDirectoryName    = "directives"
  val groupLibraryDirectoryName   = "groups"
  val rulesDirectoryName          = "rules"
  val ruleCategoriesDirectoryName = "ruleCategories"
  val parametersDirectoryName     = "parameters"

  // properties from version.properties file,
  val (
    rudderFullVersion,
    builtTimestamp
  ) = {
    val p = new java.util.Properties
    p.load(this.getClass.getClassLoader.getResourceAsStream("version.properties"))
    (
      p.getProperty("rudder-full-version"),
      p.getProperty("build-timestamp")
    )
  }

  // don't parse some elements in inventories: processes
  val INVENTORIES_IGNORE_PROCESSES: Boolean = {
    try {
      config.getBoolean("inventory.parse.ignore.processes")
    } catch {
      case ex: ConfigException => false
    }
  }

  val INVENTORIES_MAX_BEFORE_NOW: Duration = {
    try {
      Duration.fromScala(
        scala.concurrent.duration.Duration.apply(
          config.getString(
            "inventories.reject.maxAgeBeforeNow"
          )
        )
      )
    } catch {
      case ex: Exception =>
        ApplicationLogger.info(
          s"Error when reading key: 'inventories.reject.maxAgeBeforeNow', defaulting to 2 days: ${ex.getMessage}"
        )
        2.days
    }
  }

  val INVENTORIES_MAX_AFTER_NOW: Duration = {
    try {
      Duration.fromScala(
        scala.concurrent.duration.Duration.apply(
          config.getString(
            "inventories.reject.maxAgeAfterNow"
          )
        )
      )
    } catch {
      case ex: Exception =>
        ApplicationLogger.info(
          s"Error when reading key: 'inventories.reject.maxAgeAfterNow', defaulting to 12h: ${ex.getMessage}"
        )
        12.hours
    }
  }

  // the limit above which processes need an individual LDAP write request
  val INVENTORIES_THRESHOLD_PROCESSES_ISOLATED_WRITE: Int = {
    try {
      config.getInt("inventory.threshold.processes.isolatedWrite")
    } catch {
      case ex: ConfigException => 1
    }
  }

  // the number of inventories parsed and saved in parallel.
  // That number should be small, LDAP doesn't like lots of write
  // Minimum 1, 1x mean "0.5x number of cores"
  val MAX_PARSE_PARALLEL: String = {
    try {
      config.getString("inventory.parse.parallelization")
    } catch {
      case ex: ConfigException => "2"
    }
  }

  val INVENTORY_ROOT_DIR: String = {
    try {
      config.getString("inventories.root.directory")
    } catch {
      case ex: ConfigException => "/var/rudder/inventories"
    }
  }

  val INVENTORY_DIR_INCOMING: String = INVENTORY_ROOT_DIR + "/incoming"
  val INVENTORY_DIR_FAILED:   String = INVENTORY_ROOT_DIR + "/failed"
  val INVENTORY_DIR_RECEIVED: String = INVENTORY_ROOT_DIR + "/received"
  val INVENTORY_DIR_UPDATE:   String = INVENTORY_ROOT_DIR + "/accepted-nodes-updates"

  val WATCHER_ENABLE:                         Boolean  = {
    try {
      config.getBoolean("inventories.watcher.enable")
    } catch {
      case ex: ConfigException => true
    }
  }
  val RUN_WITH_SUDO_NO_ENV:                   SudoRun  = {
    try {
      if (config.getBoolean("command.with.sudo")) then WithSudo else WithoutSudo
    } catch {
      case ex: ConfigException => WithSudo
    }
  }
  val RUN_WITH_SUDO_HOOKS:                    SudoRun  = RUN_WITH_SUDO_NO_ENV match {
    case WithSudo => WithSudoPreserveEnv
    case r        => r
  }
  val WATCHER_GARBAGE_OLD_INVENTORIES_PERIOD: Duration = {
    try {
      Duration.fromScala(
        scala.concurrent.duration.Duration.apply(
          config.getString(
            "inventories.watcher.period.garbage.old"
          )
        )
      )
    } catch {
      case ex: Exception => 5.minutes
    }
  }

  val WATCHER_DELETE_OLD_INVENTORIES_AGE: Duration = {
    try {
      Duration.fromScala(
        scala.concurrent.duration.Duration.apply(config.getString("inventories.watcher.max.age.before.deletion"))
      )
    } catch {
      case _: Exception => 3.days
    }
  }

  val METRICS_NODES_DIRECTORY_GIT_ROOT = "/var/rudder/metrics/nodes"

  val METRICS_NODES_MIN_PERIOD: Duration = {
    try {
      Duration.fromScala(scala.concurrent.duration.Duration(config.getString("metrics.node.scheduler.period.min")))
    } catch {
      case ex: ConfigException       => // default
        15.minutes
      case ex: NumberFormatException =>
        ApplicationLogger.error(
          s"Error when reading key: 'metrics.node.scheduler.period.min', defaulting to 15min: ${ex.getMessage}"
        )
        15.minutes
    }
  }
  val METRICS_NODES_MAX_PERIOD: Duration = {
    try {
      Duration.fromScala(scala.concurrent.duration.Duration(config.getString("metrics.node.scheduler.period.max")))
    } catch {
      case ex: ConfigException       => // default
        4.hours
      case ex: NumberFormatException =>
        ApplicationLogger.error(
          s"Error when reading key: 'metrics.node.scheduler.period.max', defaulting to 4h: ${ex.getMessage}"
        )
        4.hours
    }
  }
  if (METRICS_NODES_MAX_PERIOD <= METRICS_NODES_MIN_PERIOD) {
    throw new IllegalArgumentException(
      s"Value for 'metrics.node.scheduler.period.max' (${METRICS_NODES_MAX_PERIOD.render}) must " +
      s"be bigger than for 'metrics.node.scheduler.period.max' (${METRICS_NODES_MIN_PERIOD.render})"
    )
  }

  val RUDDER_HEALTHCHECK_PERIOD: Duration = {
    try {
      Duration.fromScala(scala.concurrent.duration.Duration(config.getString("metrics.healthcheck.scheduler.period")))
    } catch {
      case ex: ConfigException       =>
        ApplicationLogger.info(
          "Property 'metrics.healthcheck.scheduler.period' is absent or empty in rudder.configFile. Default to 6 hours."
        )
        6.hours
      case ex: NumberFormatException =>
        ApplicationLogger.error(
          s"Error when reading key: 'metrics.node.scheduler.period.max', defaulting to 6 hours: ${ex.getMessage}"
        )
        6.hours
    }
  }

  // Store it an a Box as it's only used in Lift
  val AUTH_IDLE_TIMEOUT: Box[Duration] = {
    try {
      val timeout = config.getString("rudder.auth.idle-timeout")
      if (timeout.isEmpty) {
        Empty
      } else {
        Full(Duration.fromScala(scala.concurrent.duration.Duration.apply(timeout)))
      }
    } catch {
      case ex: Exception => Full(30.minutes)
    }
  }

  // Enforce TOTP login during auth (default: false). OTP is optional for compatibility (when "enabled" is added, be careful with defaults)
  val ENFORCE_OTP_AUTH: Boolean = {
    val default = false
    try {
      config.getBoolean("rudder.auth.otp.enforce")
    } catch {
      case ex: ConfigException =>
        ApplicationLogger.info(
          "Property 'rudder.auth.otp.enforce' is absent in rudder.configFile, defaulting to false (OTP optional)."
        )
        default
    }
  }

  val RUDDERC_CMD: String = {
    try {
      config.getString("rudder.technique.compiler.rudderc.cmd")
    } catch {
      case ex: ConfigException => "/opt/rudder/bin/rudderc"
    }
  }

  val RUDDER_PACKAGE_CMD: String = {
    try {
      config.getString("rudder.package.cmd")
    } catch {
      case ex: ConfigException => "/opt/rudder/bin/rudder package"
    }
  }

  /*
   * The INI file holding the plugin repository account, shared with `rudder package`.
   * Exposed because plugins need it too (at least the CVE plugin)
   */
  val RUDDER_PLUGIN_SETTINGS_FILE: better.files.File = root / "opt" / "rudder" / "etc" / "rudder-pkg" / "rudder-pkg.conf"

  // Comes with the rudder-server packages
  val GENERIC_METHODS_SYSTEM_LIB: String = {
    try {
      config.getString("rudder.technique.methods.systemLib")
    } catch {
      case ex: ConfigException => "/usr/share/ncf/tree/30_generic_methods"
    }
  }

  // User-defined methods + plugin methods (including windows)
  val GENERIC_METHODS_LOCAL_LIB: String = {
    try {
      config.getString("rudder.technique.methods.localLib")
    } catch {
      case ex: ConfigException => "/var/rudder/configuration-repository/ncf/30_generic_methods"
    }
  }

  /*
   * inventory accept/refuse history information clean-up.
   * These properties manage how long we keep inventory that we store when a node is accepted.
   * There is:
   * - one absolute time: duration we keep info even if the node is still present in rudder.
   * - a time after deletion: how many time we keep the inventory info after node was refused / deleted.
   */

  // how long we keep accept/refuse inventory (even if the node is still present). O means "forever if the node is node deleted"
  val KEEP_ACCEPTATION_NODE_FACT_DURATION: Duration = {
    val configKey = "rudder.inventories.pendingChoiceHistoryCleanupLatency.acceptedNode"
    try {
      Duration.fromScala(
        scala.concurrent.duration.Duration(config.getString(configKey))
      )
    } catch {
      case ex: ConfigException       => 0.days // forever
      case ex: NumberFormatException =>
        throw InitConfigValueError(
          configKey,
          "value is not formatted as a long digit and time unit (ms, s, m, h, d), example: 5 days or 5d. Leave it empty to keep forever",
          Some(ex)
        )
    }
  }

  /*
   * Duration for which a node which was refused/deleted will have its nodefact
   * available (and so viewable in the history tab of pending node).
   * 0 means "delete immediately when node is deleted or refused"
   */
  val KEEP_DELETED_NODE_FACT_DURATION: Duration = {
    val configKey = "rudder.inventories.pendingChoiceHistoryCleanupLatency.deletedNode"
    try {
      Duration.fromScala(
        scala.concurrent.duration.Duration(
          config.getString(configKey)
        )
      )
    } catch {
      case ex: ConfigException       => 30.days
      case ex: NumberFormatException =>
        throw InitConfigValueError(
          configKey,
          "value is not formatted as a long digit and time unit (ms, s, m, h, d), example: 5 days or 5d. Leave it empty to keep forever",
          Some(ex)
        )
    }
  }

  // ROOT admin user
  // We want to be able to disable that account.
  // For that, we let the user either let undefined rudder.auth.admin.login,
  // or let empty rudder.auth.admin.login or rudder.auth.admin.password
  val RUDDER_ROOT_ADMIN: Option[RudderUserDetail] = {
    def noRootAdmin = Option.empty[RudderUserDetail]
    try {
      val admin = if (config.hasPath("rudder.auth.admin.login") && config.hasPath("rudder.auth.admin.password")) {
        val login    = config.getString("rudder.auth.admin.login")
        val password = config.getString("rudder.auth.admin.password")

        if (login.isEmpty || password.isEmpty) {
          noRootAdmin
        } else {
          Some(
            RudderUserDetail(
              RudderAccount.User(
                login,
                UserPassword.unsafeHashed(password)
              ),
              UserStatus.Active,
              Set(Role.Administrator),
              ApiAuthorization.RW,
              TenantAccessGrant.All
            )
          )
        }
      } else {
        noRootAdmin
      }
      if (admin.isEmpty) {
        ApplicationLoggerPure.logEffect.info(
          "No master admin account is defined. You can define one with 'rudder.auth.admin.login' and 'rudder.auth.admin.password' properties in the configuration file"
        )
      }
      admin
    } catch {
      // presence of both fields is already checked, other configuration exception may happen consider it's absent
      case ex: Exception =>
        logger.error("Configuration of root admin has error, falling back to no root admin.", ex)
        noRootAdmin
    }
  }

  // user clean-up
  val RUDDER_USERS_CLEAN_CRON:               Option[CronExpr] = (
    try {
      config.getString("rudder.users.cleanup.cron")
    } catch {
      // missing key, perhaps due to migration, use default
      case ex: Exception => {
        val default = "0 17 1 * * ?"
        logger.info(s"`rudder.users.cleanup.cron` property is absent, using default schedule: ${default}")
        default
      }
    }
  ).toOptCron match {
    case Left(err)  =>
      logger.error(
        s"Error when parsing cron for 'rudder.users.cleanup.cron', it will be disabled: ${err.fullMsg}"
      )
      None
    case Right(opt) => opt
  }
  val RUDDER_USERS_CLEAN_LAST_LOGIN_DISABLE: Duration         =
    parseDuration("rudder.users.cleanup.account.disableAfterLastLogin", 180.days)
  val RUDDER_USERS_CLEAN_LAST_LOGIN_DELETE:  Duration         =
    parseDuration("rudder.users.cleanup.account.deleteAfterLastLogin", Duration.Infinity)
  val RUDDER_USERS_CLEAN_DELETED_PURGE:      Duration         = parseDuration("rudder.users.cleanup.purgeDeletedAfter", 30.days)
  val RUDDER_USERS_CLEAN_SESSIONS_PURGE:     Duration         = parseDuration("rudder.users.cleanup.sessions.purgeAfter", 30.days)

  def parseDuration(propName: String, default: Duration): Duration = {
    try {
      val configValue = config.getString(propName)
      configValue.toLowerCase match {
        case "never" => Duration.Infinity
        case _       => Duration.fromScala(scala.concurrent.duration.Duration(configValue))
      }
    } catch {
      case ex: ConfigException       => // default
        ApplicationLogger.info(s"Key '${propName}' is absent, defaulting to: ${default.render}")
        default
      case ex: NumberFormatException =>
        ApplicationLogger.error(
          s"Error when reading key: '${propName}', defaulting to ${default}: ${ex.getMessage}"
        )
        default
    }
  }

}

/**
 * Static initialization of Rudder services.
 * This is not a cake-pattern, just a plain object with load of lazy vals.
 */
object RudderConfig extends Loggable {

  ApplicationLogger.info(
    s"Starting Rudder ${RudderParsedProperties.rudderFullVersion} web application [build timestamp: ${RudderParsedProperties.builtTimestamp}]"
  )

  // For compatibility. We keep properties that we accessed by other services.
  // They should be class parameters.
  def rudderFullVersion                            = RudderParsedProperties.rudderFullVersion
  def RUDDER_SERVER_HSTS                           = RudderParsedProperties.RUDDER_SERVER_HSTS
  def RUDDER_SERVER_HSTS_SUBDOMAINS                = RudderParsedProperties.RUDDER_SERVER_HSTS_SUBDOMAINS
  def RUDDER_SERVER_UPLOAD_MAX_SIZE                = RudderParsedProperties.RUDDER_SERVER_UPLOAD_MAX_SIZE
  def AUTH_IDLE_TIMEOUT                            = RudderParsedProperties.AUTH_IDLE_TIMEOUT
  def WATCHER_ENABLE                               = RudderParsedProperties.WATCHER_ENABLE
  def RUDDER_BATCH_DYNGROUP_UPDATEINTERVAL         = RudderParsedProperties.RUDDER_BATCH_DYNGROUP_UPDATEINTERVAL
  def RUDDER_GIT_ROOT_CONFIG_REPO                  = RudderParsedProperties.RUDDER_GIT_ROOT_CONFIG_REPO
  def RUDDER_BCRYPT_COST                           = RudderParsedProperties.RUDDER_BCRYPT_COST
  def RUDDER_ARGON2_PARAMS                         = RudderParsedProperties.RUDDER_ARGON2_PARAMS
  def RUDDER_BATCH_TECHNIQUELIBRARY_UPDATEINTERVAL = RudderParsedProperties.RUDDER_BATCH_TECHNIQUELIBRARY_UPDATEINTERVAL
  def RUDDER_PLUGIN_SETTINGS_FILE                  = RudderParsedProperties.RUDDER_PLUGIN_SETTINGS_FILE

  //
  // These services can be called from the outer world
  // They must be typed with there abstract interface, as
  // such service must not expose implementation details
  //

  // we need that to be the first thing, and take care of Exception so that the error is
  // human understandable when the directory is not up
  val rci: RudderServiceApi = RudderConfigInit.init()

  val ApiVersions:                         List[ApiVersion]                         = rci.apiVersions
  val acceptedNodeQueryProcessor:          QueryProcessor                           = rci.acceptedNodeQueryProcessor
  val acceptedNodesDit:                    InventoryDit                             = rci.acceptedNodesDit
  val agentRegister:                       AgentRegister                            = rci.agentRegister
  val aggregateReportScheduler:            FindNewReportsExecution                  = rci.aggregateReportScheduler
  val apiAuthorizationLevelService:        DefaultApiAuthorizationLevel             = rci.apiAuthorizationLevelService
  val apiDispatcher:                       RudderEndpointDispatcher                 = rci.apiDispatcher
  val asyncComplianceService:              AsyncComplianceService                   = rci.asyncComplianceService
  val asyncDeploymentAgent:                AsyncDeploymentActor                     = rci.asyncDeploymentAgent
  val asyncWorkflowInfo:                   AsyncWorkflowInfo                        = rci.asyncWorkflowInfo
  val authenticationProviders:             AuthBackendProvidersManager              = rci.authenticationProviders
  val authorizationApiMapping:             ExtensibleAuthorizationApiMapping        = rci.authorizationApiMapping
  val automaticReportLogger:               AutomaticReportLogger                    = rci.automaticReportLogger
  val automaticReportsCleaning:            AutomaticReportsCleaning                 = rci.automaticReportsCleaning
  val campaignEventRepo:                   CampaignEventRepositoryImpl              = rci.campaignEventRepo
  val campaignRepo:                        CampaignRepository                       = rci.campaignRepo
  val campaignSerializer:                  CampaignSerializer                       = rci.campaignSerializer
  val categoryHierarchyDisplayer:          CategoryHierarchyDisplayer               = rci.categoryHierarchyDisplayer
  val changeRequestChangesSerialisation:   ChangeRequestChangesSerialisation        = rci.changeRequestChangesSerialisation
  val changeRequestChangesUnserialisation: ChangeRequestChangesUnserialisation      = rci.changeRequestChangesUnserialisation
  val changeRequestEventLogService:        ChangeRequestEventLogService             = rci.changeRequestEventLogService
  val checkTechniqueLibrary:               CheckTechniqueLibrary                    = rci.checkTechniqueLibrary
  val clearCacheService:                   ClearCacheService                        = rci.clearCacheService
  val cmdbQueryParser:                     CmdbQueryParser                          = rci.cmdbQueryParser
  val commitAndDeployChangeRequest:        CommitAndDeployChangeRequestService      = rci.commitAndDeployChangeRequest
  val complianceService:                   ComplianceAPIService                     = rci.complianceService
  val configService:                       ReadConfigService & UpdateConfigService  = rci.configService
  val configurationRepository:             ConfigurationRepository                  = rci.configurationRepository
  val databaseManager:                     DatabaseManager                          = rci.databaseManager
  val dependencyAndDeletionService:        DependencyAndDeletionService             = rci.dependencyAndDeletionService
  val policyGenerationHookService:         PolicyGenerationHookService              = rci.policyGenerationHookService
  val diffDisplayer:                       DiffDisplayer                            = rci.diffDisplayer
  val diffService:                         DiffService                              = rci.diffService
  val directiveEditorService:              DirectiveEditorService                   = rci.directiveEditorService
  val ditQueryData:                        DitQueryData                             = rci.ditQueryData
  val doobie:                              Doobie                                   = rci.doobie
  val dynGroupService:                     DynGroupService                          = rci.dynGroupService
  val eventListDisplayer:                  EventListDisplayer                       = rci.eventListDisplayer
  val eventLogCoreService:                 EventLogCoreService                      = rci.eventLogCoreService
  val eventLogApi:                         EventLogAPI                              = rci.eventLogApi
  val systemApiService:                    SystemApiService11                       = rci.systemApiService
  val eventLogDeploymentService:           EventLogDeploymentService                = rci.eventLogDeploymentService
  val eventLogDetailsService:              EventLogDetailsService                   = rci.eventLogDetailsService
  val eventLogRepository:                  EventLogRepository                       = rci.eventLogRepository
  val findExpectedReportRepository:        FindExpectedReportRepository             = rci.findExpectedReportRepository
  val gitModificationRepository:           GitModificationRepository                = rci.gitModificationRepository
  val gitRepo:                             GitRepositoryProvider                    = rci.gitRepo
  val gitRevisionProvider:                 GitRevisionProvider                      = rci.gitRevisionProvider
  val healthcheckNotificationService:      HealthcheckNotificationService           = rci.healthcheckNotificationService
  val historizeNodeCountBatch:             IOResult[Unit]                           = rci.historizeNodeCountBatch
  val instanceIdService:                   InstanceIdService                        = rci.instanceIdService
  val interpolationCompiler:               InterpolatedValueCompilerImpl            = rci.interpolationCompiler
  val inventoryEventLogService:            InventoryEventLogService                 = rci.inventoryEventLogService
  val inventoryHistoryJdbcRepository:      InventoryHistoryJdbcRepository           = rci.inventoryHistoryJdbcRepository
  val inventoryWatcher:                    InventoryFileWatcher                     = rci.inventoryWatcher
  val itemArchiveManager:                  ItemArchiveManager                       = rci.itemArchiveManager
  val jsTreeUtilService:                   JsTreeUtilService                        = rci.jsTreeUtilService
  val jsonPluginDefinition:                ReadPluginPackageInfo                    = rci.jsonPluginDefinition
  val jsonReportsAnalyzer:                 JSONReportsAnalyser                      = rci.jsonReportsAnalyzer
  val linkUtil:                            LinkUtil                                 = rci.linkUtil
  val logDisplayer:                        LogDisplayer                             = rci.logDisplayer
  val mainCampaignService:                 MainCampaignService                      = rci.mainCampaignService
  val directiveScheduleManagement:         ScheduleManagement                       = rci.directiveScheduleManagement
  val ncfTechniqueReader:                  ncf.EditorTechniqueReader                = rci.ncfTechniqueReader
  val newNodeManager:                      NewNodeManager                           = rci.newNodeManager
  val nodeDit:                             NodeDit                                  = rci.nodeDit
  val nodeFactRepository:                  NodeFactRepository                       = rci.nodeFactRepository
  val nodeGrid:                            NodeGrid                                 = rci.nodeGrid
  val pendingNodeCheckGroup:               CheckPendingNodeInDynGroups              = rci.pendingNodeCheckGroup
  val pendingNodesDit:                     InventoryDit                             = rci.pendingNodesDit
  val personIdentService:                  PersonIdentService                       = rci.personIdentService
  val pluginSettingsService:               PluginSettingsService                    = rci.pluginSettingsService
  val policyGenerationBootGuard:           zio.Promise[Nothing, Unit]               = rci.policyGenerationBootGuard
  val policyServerManagementService:       PolicyServerManagementService            = rci.policyServerManagementService
  val propertyEngineService:               PropertyEngineService                    = rci.propertyEngineService
  val propertiesRepository:                PropertiesRepository                     = rci.propertiesRepository
  val propertiesService:                   NodePropertiesService                    = rci.propertiesService
  val purgeUnreferencedSoftwares:          PurgeUnreferencedSoftwares               = rci.purgeUnreferencedSoftwares
  val staticResourceRewrite:               StaticResourceRewrite                    = rci.staticResourceRewrite
  val readOnlySoftwareDAO:                 ReadOnlySoftwareDAO                      = rci.readOnlySoftwareDAO
  val recentChangesService:                NodeChangesService                       = rci.recentChangesService
  val removeNodeService:                   RemoveNodeService                        = rci.removeNodeService
  val reportDisplayer:                     ReportDisplayer                          = rci.reportDisplayer
  val reportingService:                    ReportingService                         = rci.reportingService
  val reportsRepository:                   ReportsRepository                        = rci.reportsRepository
  val restCompletion:                      RestCompletion                           = rci.restCompletion
  val roleApiMapping:                      RoleApiMapping                           = rci.roleApiMapping
  val roAgentRunsRepository:               RoReportsExecutionRepository             = rci.roAgentRunsRepository
  val roApiAccountRepository:              RoApiAccountRepository                   = rci.roApiAccountRepository
  val roDirectiveRepository:               RoDirectiveRepository                    = rci.roDirectiveRepository
  val roLDAPConnectionProvider:            LDAPConnectionProvider[RoLDAPConnection] = rci.roLDAPConnectionProvider
  val roLDAPParameterRepository:           RoParameterRepository                    = rci.roLDAPParameterRepository
  val woLDAPParameterRepository:           WoParameterRepository                    = rci.woLDAPParameterRepository
  val roNodeGroupRepository:               RoNodeGroupRepository                    = rci.roNodeGroupRepository
  val roParameterService:                  RoParameterService                       = rci.roParameterService
  val roRuleCategoryRepository:            RoRuleCategoryRepository                 = rci.roRuleCategoryRepository
  val roRuleRepository:                    RoRuleRepository                         = rci.roRuleRepository
  val rudderApi:                           LiftHandler                              = rci.rudderApi
  val rudderDit:                           RudderDit                                = rci.rudderDit
  val rudderUserListProvider:              FileUserDetailListProvider               = rci.rudderUserListProvider
  val ruleApplicationStatus:               RuleApplicationStatusService             = rci.ruleApplicationStatus
  val ruleCategoryService:                 RuleCategoryService                      = rci.ruleCategoryService
  val rwLdap:                              LDAPConnectionProvider[RwLDAPConnection] = rci.rwLdap
  val secretEventLogService:               SecretEventLogService                    = rci.secretEventLogService
  val sharedFileApi:                       SharedFilesAPI                           = rci.sharedFileApi
  val snippetExtensionRegister:            SnippetExtensionRegister                 = rci.snippetExtensionRegister
  val srvGrid:                             SrvGrid                                  = rci.srvGrid
  val stringUuidGenerator:                 StringUuidGenerator                      = rci.stringUuidGenerator
  val techniqueRepository:                 TechniqueRepository                      = rci.techniqueRepository
  val techniqueArchiver:                   TechniqueArchiver & GitItemRepository    = rci.techniqueArchiver
  val techniqueCheckSyncService:           TechniqueCheckSyncService                = rci.techniqueCheckSyncService
  val tenantCheckLogic:                    TenantCheckLogic                         = rci.tenantCheckLogic
  val tenantService:                       TenantService                            = rci.tenantService
  val tokenGenerator:                      TokenGeneratorImpl                       = rci.tokenGenerator
  val updateDynamicGroups:                 UpdateDynamicGroups                      = rci.updateDynamicGroups
  val updateDynamicGroupsService:          DynGroupUpdaterService                   = rci.updateDynamicGroupsService
  val updateTechniqueLibrary:              UpdateTechniqueLibrary                   = rci.updateTechniqueLibrary
  val userPropertyService:                 UserPropertyService                      = rci.userPropertyService
  val userRepository:                      UserRepository                           = rci.userRepository
  val userService:                         UserService                              = rci.userService
  val otpService:                          TotpService                              = rci.otpService
  val woApiAccountRepository:              WoApiAccountRepository                   = rci.woApiAccountRepository
  val woDirectiveRepository:               WoDirectiveRepository                    = rci.woDirectiveRepository
  val woNodeGroupRepository:               WoNodeGroupRepository                    = rci.woNodeGroupRepository
  val woRuleCategoryRepository:            WoRuleCategoryRepository                 = rci.woRuleCategoryRepository
  val woRuleRepository:                    WoRuleRepository                         = rci.woRuleRepository
  val workflowEventLogService:             WorkflowEventLogService                  = rci.workflowEventLogService
  val workflowLevelService:                DefaultWorkflowLevel                     = rci.workflowLevelService
  val systemInfoService:                   SystemInfoService                        = rci.systemInfoService
  val techniqueWriter:                     TechniqueWriter                          = rci.techniqueWriter
  val yamlTechniqueSerializer:             YamlTechniqueSerializer                  = rci.yamlTechniqueSerializer

  /**
   * A method to call to force initialisation of all object and services.
   * This is a good place to check boottime things, and throws
   * "application broken - can not start" exception
   *
   * Important: if that method is not called, RudderConfig will be
   * lazy and will only be initialised on the first call to one
   * of its (public) methods.
   */
  def init(): IO[SystemError, Unit] = {

    IOResult.attempt {

      RudderParsedProperties.logRudderParsedProperties()
      ////////// bootstraps checks //////////
      // they must be out of Lift boot() because that method
      // is encapsulated in a try/catch ( see net.liftweb.http.provider.HTTPProvider.bootLift )
      rci.allBootstrapChecks.checks()
    }
  }

  def postPluginInitActions: Unit = {
    // todo: scheduler interval should be a property
    ZioRuntime.unsafeRun(
      ZIO.collectAllParDiscard(
        List(
          jsonReportsAnalyzer.start(5.seconds).forkDaemon.provideLayer(ZioRuntime.layers),
          MainCampaignService.start(mainCampaignService),
          rci.scoreService.clean()
        )
      )
    )
  }

}

/*
 * A case class holder used to transfer services from the init method in RudderConfigInit
 * to RudderConfig
 */
case class RudderServiceApi(
    roLDAPConnectionProvider:            LDAPConnectionProvider[RoLDAPConnection],
    pendingNodesDit:                     InventoryDit,
    acceptedNodesDit:                    InventoryDit,
    nodeDit:                             NodeDit,
    rudderDit:                           RudderDit,
    roRuleRepository:                    RoRuleRepository,
    woRuleRepository:                    WoRuleRepository,
    roNodeGroupRepository:               RoNodeGroupRepository,
    woNodeGroupRepository:               WoNodeGroupRepository,
    techniqueRepository:                 TechniqueRepository,
    techniqueArchiver:                   TechniqueArchiver & GitItemRepository,
    updateTechniqueLibrary:              UpdateTechniqueLibrary,
    roDirectiveRepository:               RoDirectiveRepository,
    woDirectiveRepository:               WoDirectiveRepository,
    readOnlySoftwareDAO:                 ReadOnlySoftwareDAO,
    eventLogRepository:                  EventLogRepository,
    eventLogDetailsService:              EventLogDetailsService,
    reportingService:                    ReportingService,
    complianceService:                   ComplianceAPIService,
    asyncComplianceService:              AsyncComplianceService,
    cmdbQueryParser:                     CmdbQueryParser,
    inventoryHistoryJdbcRepository:      InventoryHistoryJdbcRepository,
    inventoryEventLogService:            InventoryEventLogService,
    ruleApplicationStatus:               RuleApplicationStatusService,
    propertyEngineService:               PropertyEngineService,
    newNodeManager:                      NewNodeManager,
    nodeGrid:                            NodeGrid,
    jsTreeUtilService:                   JsTreeUtilService,
    directiveEditorService:              DirectiveEditorService,
    userPropertyService:                 UserPropertyService,
    eventListDisplayer:                  EventListDisplayer,
    asyncDeploymentAgent:                AsyncDeploymentActor,
    policyServerManagementService:       PolicyServerManagementService,
    updateDynamicGroupsService:          DynGroupUpdaterService,
    updateDynamicGroups:                 UpdateDynamicGroups,
    purgeUnreferencedSoftwares:          PurgeUnreferencedSoftwares,
    databaseManager:                     DatabaseManager,
    automaticReportsCleaning:            AutomaticReportsCleaning,
    checkTechniqueLibrary:               CheckTechniqueLibrary,
    automaticReportLogger:               AutomaticReportLogger,
    removeNodeService:                   RemoveNodeService,
    reportDisplayer:                     ReportDisplayer,
    dependencyAndDeletionService:        DependencyAndDeletionService,
    itemArchiveManager:                  ItemArchiveManager,
    personIdentService:                  PersonIdentService,
    gitRevisionProvider:                 GitRevisionProvider,
    logDisplayer:                        LogDisplayer,
    acceptedNodeQueryProcessor:          QueryProcessor,
    categoryHierarchyDisplayer:          CategoryHierarchyDisplayer,
    dynGroupService:                     DynGroupService,
    ditQueryData:                        DitQueryData,
    reportsRepository:                   ReportsRepository,
    eventLogDeploymentService:           EventLogDeploymentService,
    srvGrid:                             SrvGrid,
    findExpectedReportRepository:        FindExpectedReportRepository,
    roApiAccountRepository:              RoApiAccountRepository,
    woApiAccountRepository:              WoApiAccountRepository,
    roAgentRunsRepository:               RoReportsExecutionRepository,
    pendingNodeCheckGroup:               CheckPendingNodeInDynGroups,
    allBootstrapChecks:                  BootstrapChecks,
    authenticationProviders:             AuthBackendProvidersManager,
    rudderUserListProvider:              FileUserDetailListProvider,
    restCompletion:                      RestCompletion,
    sharedFileApi:                       SharedFilesAPI,
    eventLogCoreService:                 EventLogCoreService,
    eventLogApi:                         EventLogAPI,
    systemApiService:                    SystemApiService11,
    staticResourceRewrite:               StaticResourceRewrite,
    stringUuidGenerator:                 StringUuidGenerator,
    inventoryWatcher:                    InventoryFileWatcher,
    configService:                       ReadConfigService & UpdateConfigService,
    historizeNodeCountBatch:             IOResult[Unit],
    policyGenerationBootGuard:           zio.Promise[Nothing, Unit],
    healthcheckNotificationService:      HealthcheckNotificationService,
    jsonPluginDefinition:                ReadPluginPackageInfo,
    pluginSettingsService:               PluginSettingsService,
    rudderApi:                           LiftHandler,
    authorizationApiMapping:             ExtensibleAuthorizationApiMapping,
    roleApiMapping:                      RoleApiMapping,
    roRuleCategoryRepository:            RoRuleCategoryRepository,
    woRuleCategoryRepository:            WoRuleCategoryRepository,
    workflowLevelService:                DefaultWorkflowLevel,
    ncfTechniqueReader:                  EditorTechniqueReader,
    recentChangesService:                NodeChangesService,
    ruleCategoryService:                 RuleCategoryService,
    snippetExtensionRegister:            SnippetExtensionRegister,
    clearCacheService:                   ClearCacheService,
    linkUtil:                            LinkUtil,
    userRepository:                      UserRepository,
    userService:                         UserService,
    apiVersions:                         List[ApiVersion],
    apiDispatcher:                       RudderEndpointDispatcher,
    otpService:                          TotpService,
    configurationRepository:             ConfigurationRepository,
    roParameterService:                  RoParameterService,
    agentRegister:                       AgentRegister,
    asyncWorkflowInfo:                   AsyncWorkflowInfo,
    commitAndDeployChangeRequest:        CommitAndDeployChangeRequestService,
    doobie:                              Doobie,
    workflowEventLogService:             WorkflowEventLogService,
    changeRequestEventLogService:        ChangeRequestEventLogService,
    changeRequestChangesUnserialisation: ChangeRequestChangesUnserialisation,
    diffService:                         DiffService,
    diffDisplayer:                       DiffDisplayer,
    rwLdap:                              LDAPConnectionProvider[RwLDAPConnection],
    apiAuthorizationLevelService:        DefaultApiAuthorizationLevel,
    tokenGenerator:                      TokenGeneratorImpl,
    roLDAPParameterRepository:           RoParameterRepository,
    woLDAPParameterRepository:           WoParameterRepository,
    interpolationCompiler:               InterpolatedValueCompilerImpl,
    policyGenerationHookService:         PolicyGenerationHookService,
    campaignEventRepo:                   CampaignEventRepositoryImpl,
    campaignRepo:                        CampaignRepository,
    mainCampaignService:                 MainCampaignService,
    directiveScheduleManagement:         ScheduleManagement,
    campaignSerializer:                  CampaignSerializer,
    jsonReportsAnalyzer:                 JSONReportsAnalyser,
    aggregateReportScheduler:            FindNewReportsExecution,
    secretEventLogService:               SecretEventLogService,
    changeRequestChangesSerialisation:   ChangeRequestChangesSerialisation,
    gitRepo:                             GitRepositoryProvider,
    gitModificationRepository:           GitModificationRepository,
    inventorySaver:                      NodeFactInventorySaver,
    inventoryDitService:                 InventoryDitService,
    nodeFactRepository:                  NodeFactRepository,
    scoreServiceManager:                 ScoreServiceManager,
    scoreService:                        ScoreService,
    tenantCheckLogic:                    TenantCheckLogic,
    tenantService:                       TenantService,
    computeNodeStatusReportService:      ComputeNodeStatusReportService & HasNodeStatusReportUpdateHook,
    scoreRepository:                     ScoreRepository,
    propertiesRepository:                PropertiesRepository,
    propertiesService:                   NodePropertiesService,
    techniqueCheckSyncService:           TechniqueCheckSyncService,
    ruleValGeneratedHookService:         RuleValGeneratedHookService,
    instanceIdService:                   InstanceIdService,
    systemInfoService:                   SystemInfoService,
    techniqueWriter:                     TechniqueWriter,
    yamlTechniqueSerializer:             YamlTechniqueSerializer
)

/*
 * This object is in charge of class instantiation in a method to avoid dead lock.
 * See: https://issues.rudder.io/issues/22645
 */

/*
 * We don't want to expose the raw (non tenant filtered) repository, but we still may have
 * some need for it, so at least we put it in a clearly named data structure:
 * - storage is the raw backend, not tenant filtered,
 * - repository is the think to use, tenant aware.
 */
final case class TenantScopedRead[RO, STORAGE](repository: RO, storage: STORAGE)
final case class TenantScopedWrite[WO, STORAGE](repository: WO, storage: STORAGE)

object RudderConfigInit {
  import RudderParsedProperties.*

  /**
   * Catch all exception during initialization that would prevent initialization.
   * All exception are catched and will stop the application on boot.
   *
   * Throwing this is more transparent, otherwise the raw error could be unclear
   */
  sealed abstract class InitError(val msg: String, val cause: Option[Throwable])
      extends Throwable(msg, cause.orNull, false, false)

  final case class InitConfigValueError(configKey: String, errMsg: String, override val cause: Option[Throwable])
      extends InitError(
        s"Config value error for '$configKey': $errMsg",
        cause
      )

  def init(): RudderServiceApi = {
    // modularization of the method needed to avoid "platform restriction a parameter list's length cannot exceed 254"
    // see https://issues.rudder.io/issues/26416 and related issues
    import GitArchiversInit.*

    BootProgress.advance(BootStep(BootPhase.Services, "instantiate Rudder services"))

    // a buffer to store (init) effects that need to be run before end of init, and we want to
    // have only one "runNow" for them
    val deferredEffects: scala.collection.mutable.Buffer[IOResult[?]] = scala.collection.mutable.Buffer()

    // test connection is up and try to make an human understandable error message.
    ApplicationLogger.debug(s"Test if LDAP connection is active")

    lazy val writeAllAgentSpecificFiles = new WriteAllAgentSpecificFiles(agentRegister)

    // all cache that need to be cleared are stored here
    lazy val clearableCache: Seq[CachedRepository] = Seq(
      cachedAgentRunRepository,
      recentChangesService
    )

    lazy val pluginSettingsService = new FilePluginSettingsService(
      RUDDER_PLUGIN_SETTINGS_FILE,
      configService.rudder_setup_done().chainError("Could not get 'setup done' property"),
      (done: Boolean) => configService.set_rudder_setup_done(value = done).chainError("Could not get 'setup done' property")
    )

    lazy val rudderPackageService = new RudderPackageCmdService(RUDDER_PACKAGE_CMD, RUN_WITH_SUDO_NO_ENV)
    lazy val pluginSystemService  = new PluginsServiceImpl(
      rudderPackageService,
      PluginsInfo.plugins,
      rudderFullVersion
    )

    /////////////////////////////////////////////////
    ////////// pluggable service providers //////////
    /////////////////////////////////////////////////

    /*
     * Pluggable service:
     * - Rudder Agent (agent type, agent os)
     * - API ACL
     * - Change Validation workflow
     * - User authentication backends
     * - User authorization capabilities
     */
    // Pluggable agent register
    lazy val agentRegister = new AgentRegister()

    // Plugin input interface to
    lazy val apiAuthorizationLevelService = new DefaultApiAuthorizationLevel(LiftApiProcessingLogger)

    // Plugin input interface for alternative workflow
    lazy val workflowLevelService = new DefaultWorkflowLevel(
      new NoWorkflowServiceImpl(
        commitAndDeployChangeRequest
      )
    )

    // Plugin input interface for alternative authentication providers
    lazy val authenticationProviders = new AuthBackendProvidersManager()

    // Plugin input interface for Authorization for API
    lazy val authorizationApiMapping = new ExtensibleAuthorizationApiMapping(Nil)

    ////////// end pluggable service providers //////////

    lazy val roleApiMapping = new RoleApiMapping(authorizationApiMapping)

    lazy val passwordEncoderDispatcher = {
      new PasswordEncoderDispatcher(
        bcryptCost = RUDDER_BCRYPT_COST,
        argon2Params = RUDDER_ARGON2_PARAMS
      )
    }

    // rudder user list
    lazy val rudderUserListProvider: FileUserDetailListProvider = {
      UserFileProcessing.getUserResourceFile().either.runNow match {
        case Right(resource) =>
          new FileUserDetailListProvider(roleApiMapping, resource, passwordEncoderDispatcher)
        case Left(err)       =>
          ApplicationLogger.error(err.fullMsg)
          // make the application not available
          throw new jakarta.servlet.UnavailableException(s"Error when trying to parse Rudder users file, aborting.")
      }
    }

    lazy val ruleCategoryRead: TenantScopedRead[RoRuleCategoryRepository, RoLDAPRuleCategoryRepository] = {
      val storage = new RoLDAPRuleCategoryRepository(
        rudderDitImpl,
        roLdap,
        ldapEntityMapper,
        ruleCatReadWriteMutex
      )

      TenantScopedRead(new RoTenantRuleCategoryRepo(tenantCheckLogic, storage), storage)
    }

    lazy val ruleCategoryWrite
        : TenantScopedWrite[WoRuleCategoryRepository & RuleCategoryWriteDecider, WoLDAPRuleCategoryRepository] = {
      val storage = new WoLDAPRuleCategoryRepository(
        ruleCategoryRead.storage,
        rwLdap,
        stringUuidGenerator,
        gitRuleCategoryArchiver,
        personIdentServiceImpl,
        RUDDER_AUTOARCHIVEITEMS
      )

      TenantScopedWrite(new WoTenantRuleCategoryRepo(tenantCheckLogic, storage, ruleCategoryRead.storage), storage)
    }

    lazy val ruleCategoryService: RuleCategoryService = new RuleCategoryService()

    lazy val changeRequestEventLogService: ChangeRequestEventLogService = new ChangeRequestEventLogServiceImpl(eventLogRepository)
    lazy val secretEventLogService:        SecretEventLogService        = new SecretEventLogServiceImpl(eventLogRepository)

    lazy val xmlSerializer = XmlSerializerImpl(
      ruleSerialisation,
      directiveSerialisation,
      nodeGroupSerialisation,
      globalParameterSerialisation,
      ruleCategorySerialisation
    )

    lazy val xmlUnserializer         = XmlUnserializerImpl(
      ruleUnserialisation,
      directiveUnserialisation,
      nodeGroupUnserialisation,
      globalParameterUnserialisation,
      ruleCategoryUnserialisation
    )
    lazy val workflowEventLogService = new WorkflowEventLogServiceImpl(eventLogRepository, stringUuidGenerator)
    lazy val diffService: DiffService = new DiffServiceImpl()
    lazy val diffDisplayer = new DiffDisplayer(linkUtil)
    lazy val commitAndDeployChangeRequest: CommitAndDeployChangeRequestService = {
      new CommitAndDeployChangeRequestServiceImpl(
        stringUuidGenerator,
        directiveRead.repository,
        directiveWrite.repository,
        groupRead.repository,
        groupWrite.repository,
        ruleRead.repository,
        ruleWrite.repository,
        globalPropertyRead.repository,
        globalPropertyWrite.repository,
        asyncDeploymentAgent,
        dependencyAndDeletionService,
        configService.rudder_workflow_enabled,
        xmlSerializer,
        xmlUnserializer,
        sectionSpecParser,
        dynGroupUpdaterService
      )
    }

    lazy val roParameterService: RoParameterService = roParameterServiceImpl

    //////////////////////////////////////////////////////////////////////////////////////////
    ///////////////////////////////////////// REST ///////////////////////////////////////////
    //////////////////////////////////////////////////////////////////////////////////////////

    lazy val zioJsonExtractor = new ZioJsonExtractor(queryParser)

    lazy val tokenGenerator = new TokenGeneratorImpl(32)

    lazy val staticResourceRewrite = new StaticResourceRewrite(rudderFullVersion, instanceIdService.instanceId)

    // implementation of user lookup using the `onBeginServicing` from LiftRules to set the current user
    implicit lazy val userService: UserService = CurrentUser

    lazy val userRepository:   UserRepository = new JdbcUserRepository(doobie)
    // batch for cleaning users
    lazy val userCleanupBatch: CleanupUsers   = new CleanupUsers(
      userRepository,
      IOResult.attempt(rudderUserListProvider.authConfig.users.filter(!_._2.isAdmin).keys.toList),
      RUDDER_USERS_CLEAN_CRON,
      RUDDER_USERS_CLEAN_LAST_LOGIN_DISABLE,
      RUDDER_USERS_CLEAN_LAST_LOGIN_DELETE,
      RUDDER_USERS_CLEAN_DELETED_PURGE,
      RUDDER_USERS_CLEAN_SESSIONS_PURGE,
      List(DefaultAuthBackendProvider.FILE, DefaultAuthBackendProvider.ROOT_ADMIN)
    )

    lazy val editorTechniqueYamlReader: EditorTechniqueYamlReader = new EditorTechniqueYamlReaderImpl(
      yamlTechniqueSerializer
    )
    lazy val ncfTechniqueReader = new EditorTechniqueReaderImpl(
      stringUuidGenerator,
      personIdentService,
      gitConfigRepo,
      prettyPrinter,
      gitModificationRepository,
      RUDDER_CHARSET.name,
      RUDDER_GROUP_OWNER_CONFIG_REPO,
      editorTechniqueYamlReader,
      typeParameterService,
      RUDDERC_CMD,
      GENERIC_METHODS_SYSTEM_LIB,
      GENERIC_METHODS_LOCAL_LIB
    )

    lazy val techniqueSerializer = new TechniqueSerializer(typeParameterService)

    lazy val yamlTechniqueSerializer = new YamlTechniqueSerializer(resourceFileService, stringUuidGenerator)

    lazy val linkUtil = new LinkUtil(ruleRead.repository, groupRead.repository, directiveRead.repository, nodeFactRepository)

    // REST API - old
    lazy val restCompletion =
      new RestCompletion(new RestCompletionService(directiveRead.repository, ruleRead.repository), userService)

    lazy val clearCacheService = new ClearCacheServiceImpl(
      nodeConfigurationHashRepo,
      asyncDeploymentAgent,
      eventLogRepository,
      stringUuidGenerator,
      clearableCache
    )
    lazy val systemInfoService: SystemInfoService = new SystemInfoServiceImpl(
      getNodeMetrics,
      nodeFactRepository,
      instanceIdService,
      policyServerManagementService
    )

    lazy val techniqueArchiver = new TechniqueArchiverImpl(
      gitConfigRepo,
      prettyPrinter,
      gitModificationRepository,
      personIdentService,
      techniqueParser,
      techniqueCompiler,
      RUDDER_GROUP_OWNER_CONFIG_REPO,
      stringUuidGenerator
    )

    lazy val techniqueCompiler: TechniqueCompiler = new RuddercTechniqueCompiler(
      new RuddercServiceImpl(RUDDERC_CMD, 5.seconds),
      _.path.toString,
      RUDDER_GIT_ROOT_CONFIG_REPO
    )

    lazy val techniqueStatusService: ReadEditorTechniqueCheckResult = new TechniqueCheckStatusService(
      ncfTechniqueReader,
      techniqueCompiler
    )

    lazy val techniqueStatusReaderService: ReadEditorTechniqueActiveStatus = new TechniqueActiveStatusService(
      directiveRead.repository
    )

    lazy val (
      techniqueCheckSyncService: TechniqueCheckSyncService,
      techniqueCompilationCache: TechniqueCompilationSyncService
    ) = {
      val sync = {
        TechniqueCheckActorSync
          .make(asyncDeploymentAgent, techniqueStatusService, techniqueStatusReaderService)
          .runNow
      }
      techniqueRepositoryImpl
        .registerCallback(new CheckSyncOnTechniqueCallback("CheckSync", 10000, sync))
      (sync, sync)
    }

    /*
     * Tenant filtering proxy for techniques "repo".
     */
    lazy val techniqueWrite: TenantScopedWrite[TechniqueWriter & TechniqueFilesWriteDecider, TechniqueWriter] = {
      val ncfTechniqueWriter: TechniqueWriter = new TechniqueWriterImpl(
        techniqueArchiver,
        updateTechniqueLibrary,
        new DeleteEditorTechniqueImpl(
          techniqueArchiver,
          updateTechniqueLibrary,
          directiveRead.repository,
          directiveWrite.repository,
          techniqueRepository,
          workflowLevelService,
          techniqueCheckSyncService,
          ncfTechniqueReader,
          eventLogRepository,
          RUDDER_GIT_ROOT_CONFIG_REPO
        ),
        techniqueCompiler,
        techniqueCompilationCache,
        ncfTechniqueReader,
        eventLogRepository,
        RUDDER_GIT_ROOT_CONFIG_REPO
      )
      TenantScopedWrite(
        new TenantScopedTechniqueWriter(ncfTechniqueWriter, techniqueRepository, tenantCheckLogic),
        ncfTechniqueWriter
      )
    }

    lazy val techniqueCategoryWrite
        : TenantScopedWrite[TechniqueCategoryWriter & TechniqueCategoryWriteDecider, TechniqueCategoryWriter] = {
      TenantScopedWrite(
        new TenantScopedTechniqueCategoryWriter(ncfTechniqueCategoryWriter, techniqueRepository, tenantCheckLogic),
        ncfTechniqueCategoryWriter
      )
    }

    lazy val ncfTechniqueCategoryWriter: TechniqueCategoryWriter = new TechniqueCategoryWriterImpl(
      techniqueArchiver,
      updateTechniqueLibrary,
      techniqueRepository,
      RUDDER_GIT_ROOT_CONFIG_REPO
    )

    lazy val pipelinedInventoryParser: InventoryParser = {
      val fusionReportParser = {
        new FusionInventoryParser(
          stringUuidGenerator,
          rootParsingExtensions = Nil,
          contentParsingExtensions = Nil,
          ignoreProcesses = INVENTORIES_IGNORE_PROCESSES
        )
      }

      new DefaultInventoryParser(
        fusionReportParser,
        Seq(
          new PreInventoryParserCheckConsistency,
          new PreInventoryParserCheckInventoryAge(INVENTORIES_MAX_BEFORE_NOW, INVENTORIES_MAX_AFTER_NOW)
        )
      )
    }

    lazy val gitFactRepoProvider = {
      // execute pre connection checks before anything else. Both here and in the other connection to ensure it's
      // executed before everything.
      earlyChecks.initialize()

      BootProgress.step(BootPhase.Git, "open node fact git repository") {
        GitRepositoryProviderImpl
          .make(RUDDER_GIT_ROOT_FACT_REPO)
          .runOrDie(err => new RuntimeException(s"Error when initializing git configuration repository: " + err.fullMsg))
      }
    }
    lazy val gitFactRepoGC       = GitGC.make(gitFactRepoProvider, RUDDER_GIT_GC)
    gitFactRepoGC.start()
    lazy val gitFactStorage      = if (RUDDER_GIT_FACT_WRITE_NODES) {
      BootProgress.step(BootPhase.Git, "check node fact git repository") {
        val r =
          new GitNodeFactStorageImpl(gitFactRepoProvider, Some(RUDDER_GROUP_OWNER_CONFIG_REPO), RUDDER_GIT_FACT_COMMIT_NODES)
        r.checkInit().runOrDie(err => new RuntimeException(s"Error when checking fact repository init: " + err.fullMsg))
        r
      }
    } else NoopFactStorage

    lazy val ldapNodeFactStorage = new LdapNodeFactStorage(
      rwLdap,
      nodeDit,
      inventoryDitService,
      ldapEntityMapper,
      inventoryMapper,
      nodeReadWriteMutex,
      deprecated.ldapFullInventoryRepository,
      deprecated.softwareInventoryDAO,
      deprecated.ldapSoftwareSave,
      stringUuidGenerator,
      RUDDER_NODEFACTS_BULK_LOAD_AT_BOOT
    )

    lazy val getNodeBySoftwareName = new SoftDaoGetNodesBySoftwareName(deprecated.softwareInventoryDAO)

    lazy val tenantService    = InMemoryTenantService.make(Nil).runNow
    lazy val tenantCheckLogic = new DefaultTenantCheckLogic(tenantService)

    lazy val nodeFactRepository = {

      val callbacks = Chunk[NodeFactChangeEventCallback](
        new AppLogNodeFactChangeEventCallback(),
        new EventLogsNodeFactChangeEventCallback(eventLogRepository),
        new HistorizeNodeState(
          inventoryHistoryJdbcRepository,
          ldapNodeFactStorage,
          gitFactStorage,
          (KEEP_DELETED_NODE_FACT_DURATION.getSeconds == 0)
        )
      )

      val repo = BootProgress.step(BootPhase.NodeFacts, "load pending and accepted node facts from LDAP") {
        CoreNodeFactRepository.make(ldapNodeFactStorage, getNodeBySoftwareName, tenantService, tenantCheckLogic, callbacks).runNow
      }
      repo
    }

    // need to be done here to avoid cyclic dependencies
    deferredEffects.append(
      nodeFactRepository.registerChangeCallbackAction(
        new GenerationOnChange(updateDynamicGroups, asyncDeploymentAgent, stringUuidGenerator)
      )
    )
    deferredEffects.append(
      nodeFactRepository.registerChangeCallbackAction(
        new CacheInvalidateNodeFactEventCallback(cachedNodeConfigurationService, computeNodeStatusReportService, Nil)
      )
    )
    deferredEffects.append(
      nodeFactRepository.registerChangeCallbackAction(
        new ScoreUpdateOnNodeFactChange(scoreServiceManager, scoreService)
      )
    )

    lazy val propertiesRepository: PropertiesRepository =
      InMemoryPropertiesRepository.make(nodeFactRepository, tenantCheckLogic).runNow

    lazy val propertiesService: NodePropertiesService =
      new NodePropertiesServiceImpl(globalPropertyRead.repository, groupRead.repository, nodeFactRepository, propertiesRepository)

    lazy val propertiesSyncService: NodePropertiesSyncService =
      new NodePropertiesSyncServiceImpl(propertiesService, propertiesRepository, asyncDeploymentAgent)

    lazy val inventorySaver = new NodeFactInventorySaver(
      nodeFactRepository,
      (
        CheckOsType
        // removed: noe and machine go together, and we have UUIDs for nodes
        // :: automaticMerger
        // :: CheckMachineName
        :: new LastInventoryDate()
        :: AddIpValues
        // removed: we only store the files, not LDIF of changes
        // :: new LogInventoryPreCommit(inventoryMapper, ldifInventoryLogger)
        :: Nil
      ),
      (
        // removed: nodes are fully deleted now
//      new PendingNodeIfNodeWasRemoved(fullInventoryRepository)
        // already commited in fact repos
//      new FactRepositoryPostCommit[Unit](factRepo, nodeFactInfoService)
        // deprecated: we use fact repo now
//      :: new PostCommitLogger(ldifInventoryLogger)
        new PostCommitInventoryHooks[Unit](HOOKS_D, HOOKS_IGNORE_SUFFIXES, nodeFactRepository, RUN_WITH_SUDO_HOOKS)
        // removed: this is done as a callback of CoreNodeFactRepos
        // :: new TriggerPolicyGenerationPostCommit[Unit](asyncDeploymentAgent, stringUuidGenerator)
        :: Nil
      )
    )

    lazy val inventoryProcessorInternal = {
      val checkLdapAlive: () => IOResult[Unit] = { () =>
        for {
          con <- rwLdap
          res <- con.get(pendingNodesDit.NODES.dn, "1.1")
        } yield {
          ()
        }
      }
      val maxParallel = {
        try {
          val user = if (MAX_PARSE_PARALLEL.endsWith("x")) {
            val xx = MAX_PARSE_PARALLEL.substring(0, MAX_PARSE_PARALLEL.size - 1)
            java.lang.Double.parseDouble(xx) * java.lang.Runtime.getRuntime.availableProcessors()
          } else {
            java.lang.Double.parseDouble(MAX_PARSE_PARALLEL)
          }
          Math.max(1, user).toLong
        } catch {
          case ex: Exception =>
            // logs are not available here
            println(
              s"ERROR Error when parsing configuration properties for the parallelization of inventory processing. " +
              s"Expecting a positive integer or number of time the available processors. Default to '0.5x': " +
              s"inventory.parse.parallelization=${MAX_PARSE_PARALLEL}"
            )
            Math.max(1, Math.ceil(java.lang.Runtime.getRuntime.availableProcessors().toDouble / 2).toLong)
        }
      }
      new InventoryProcessor(
        pipelinedInventoryParser,
        inventorySaver,
        maxParallel,
        // it's always rudder doing these checking queries
        new InventoryDigestServiceV1((id: NodeId) =>
          nodeFactRepository.get(id)(using QueryContext.systemQC, SelectNodeStatus.Accepted)
        ),
        checkLdapAlive
      )
    }

    lazy val inventoryProcessor = {
      val mover = new InventoryMover(
        INVENTORY_DIR_RECEIVED,
        INVENTORY_DIR_FAILED,
        new InventoryFailedHook(
          HOOKS_D,
          HOOKS_IGNORE_SUFFIXES,
          RUN_WITH_SUDO_HOOKS
        )
      )
      new DefaultProcessInventoryService(inventoryProcessorInternal, mover)
    }

    lazy val inventoryWatcher = {
      val ageLimits     = InventoryAgeLimits(purgeAfter = WATCHER_DELETE_OLD_INVENTORIES_AGE, waitForSignature = 3.minutes)
      val fileProcessor = ProcessFile.start(inventoryProcessor, INVENTORY_DIR_INCOMING, INVENTORY_DIR_UPDATE, ageLimits).runNow

      new InventoryFileWatcher(
        fileProcessor,
        INVENTORY_DIR_INCOMING,
        INVENTORY_DIR_UPDATE,
        ageLimits,
        WATCHER_GARBAGE_OLD_INVENTORIES_PERIOD
      )
    }

    lazy val cleanOldInventoryBatch = {
      new PurgeOldInventoryData(
        RUDDER_INVENTORIES_CLEAN_CRON,
        RUDDER_INVENTORIES_CLEAN_AGE,
        List(better.files.File(INVENTORY_DIR_FAILED), better.files.File(INVENTORY_DIR_RECEIVED)),
        inventoryHistoryJdbcRepository,
        KEEP_ACCEPTATION_NODE_FACT_DURATION,
        KEEP_DELETED_NODE_FACT_DURATION
      )
    }

    lazy val pluginsIndexFile     = root / "var" / "rudder" / "packages" / "index.json"
    lazy val jsonPluginDefinition = new ReadPluginPackageInfo(pluginsIndexFile)

    lazy val resourceFileService = new GitResourceFileService(gitConfigRepo)

    /* **********************
     *         API
     * **********************
     */

    /*
     * Some API need to be exposed
     */

    // RudderConfig.complianceService used in NodeGroupForm
    lazy val complianceAPIService = new ComplianceAPIService(
      ruleRead.repository,
      nodeFactRepository,
      groupRead.repository,
      reportingService,
      directiveRead.repository,
      globalComplianceModeService.getGlobalComplianceMode,
      configService.rudder_global_policy_mode()
    )

    // need to be exposed for Snapshot page
    lazy val systemApiService11 = new SystemApiService11(
      updateTechniqueLibrary,
      clearCacheService,
      asyncDeploymentAgent,
      stringUuidGenerator,
      updateDynamicGroups,
      itemArchiveManager,
      personIdentService,
      gitConfigRepo
    )

    lazy val apiDispatcher = new RudderEndpointDispatcher(LiftApiProcessingLogger)

    lazy val systemTokenSecret = ApiTokenSecret.generate(tokenGenerator, suffix = "system")

    // OTP (Two-Factor Authentication) service
    lazy val totpRepository    = new JdbcTotpRepository(doobie)
    lazy val userTotpValidator = new UserTotpValidator(userRepository, totpRepository)
    lazy val totpService       = OtpJavaTotpService
      .make(
        enabledOtp = ENFORCE_OTP_AUTH,
        validator = userTotpValidator,
        totpRepository = totpRepository
      )
      .runNow

    // we need to init API internal services into the {} block to avoid bug https://issues.rudder.io/issues/26416
    // need to be out of RudderApi else "Platform restriction: a parameter list's length cannot exceed 254."
    lazy val rudderApi = ApiInit.api

    object ApiInit {
      import com.normation.rudder.rest.lift.*
      // need to be out of RudderApi else "Platform restriction: a parameter list's length cannot exceed 254."

      // Internal APIs
      lazy val sharedFileApi       =
        new SharedFilesAPI(userService, RUDDER_DIR_SHARED_FILES_FOLDER, RUDDER_GIT_ROOT_CONFIG_REPO)
      lazy val eventLogCoreService = new EventLogServiceImpl(logRepository)
      lazy val eventLogApi         = {
        // inlined: RudderConfigInit is at the JVM limit of 254 parameters, it can't take more lazy val
        val itemRollbackRepository = new ItemRollbackRepositoryImpl(
          ruleRead.repository,
          ruleWrite.repository,
          directiveWrite.repository,
          groupRead.repository,
          groupWrite.repository,
          globalPropertyRead.repository,
          globalPropertyWrite.repository,
          gitConfigRepo,
          parseRules,
          parseActiveTechniqueLibrary,
          parseGlobalParameter,
          parseGroupLibrary,
          logRepository,
          asyncDeploymentAgentImpl,
          techniqueWrite.repository,
          yamlTechniqueSerializer,
          archiveSemaphore
        )
        new EventLogAPI(
          new RestEventLogService(
            eventLogRepository,
            eventLogDetailsGenerator,
            personIdentService,
            new ItemRollbackServiceImpl(gitModificationRepository, eventLogRepository, itemRollbackRepository)
          ),
          eventLogCoreService,
          eventLogDetailsGenerator
        )
      }
      lazy val quicksearchApi      = new QuicksearchApi(
        new FullQuickSearchService()(using
          roLDAPConnectionProvider,
          nodeDit,
          acceptedNodesDit,
          rudderDit,
          directiveRead.repository,
          nodeFactRepository,
          ncfTechniqueReader
        ),
        linkUtil
      )

      lazy val otpApi = new OtpApi(totpService)

      lazy val ruleApiService13 = {
        new RuleApiService14(
          ruleRead.repository,
          ruleWrite.repository,
          configurationRepository,
          stringUuidGenerator,
          asyncDeploymentAgent,
          workflowLevelService,
          ruleCategoryRead.repository,
          ruleCategoryWrite.repository,
          directiveRead.repository,
          groupRead.repository,
          nodeFactRepository,
          configService.rudder_global_policy_mode,
          ruleApplicationStatus
        )
      }

      lazy val parameterApiService14 = {
        new ParameterApiService14(
          globalPropertyRead.repository,
          workflowLevelService
        )
      }

      lazy val hookApiService = new HookApiService(HOOKS_D, HOOKS_IGNORE_SUFFIXES)

      lazy val ruleInternalApiService =
        new RuleInternalApiService(ruleRead.repository, groupRead.repository, ruleCategoryRead.repository, nodeFactRepository)

      lazy val groupInternalApiService = new GroupInternalApiService(groupRead.repository)

      lazy val systemApiService13 = new SystemApiService13(
        healthcheckService,
        healthcheckNotificationService,
        deprecated.softwareService
      )

      lazy val archiveApi = {
        val archiveBuilderService = {
          new ZipArchiveBuilderService(
            new FileArchiveNameService(),
            configurationRepository,
            gitParseTechniqueLibrary,
            groupRead.repository,
            ruleRead.repository,
            ruleCategoryRead.repository,
            directiveRead.repository,
            techniqueRepository,
            nodeFactRepository,
            tenantCheckLogic
          )
        }
        // fixe archive name to make it simple to test
        val rootDirName           = "archive".succeed
        new com.normation.rudder.rest.lift.ArchiveApi(
          archiveBuilderService,
          rootDirName,
          new ZipArchiveReaderImpl(queryParser, techniqueParser),
          new SaveArchiveServicebyRepo(
            techniqueArchiver,
            techniqueWrite.repository,
            techniqueCategoryWrite.repository,
            techniqueReader,
            techniqueRepository,
            directiveRead.repository,
            directiveWrite.repository,
            groupRead.repository,
            groupWrite.repository,
            ruleRead.repository,
            ruleWrite.repository,
            ruleCategoryRead.repository,
            ruleCategoryWrite.repository,
            updateTechniqueLibrary,
            asyncDeploymentAgent,
            stringUuidGenerator,
            tenantCheckLogic
          ),
          new CheckArchiveServiceImpl(techniqueRepository)
        )
      }

      lazy val apiModules = {
        import com.normation.rudder.rest.lift.*

        List(
          new ComplianceApi(complianceAPIService, directiveRead.repository),
          new GroupsApi(
            propertiesService,
            zioJsonExtractor,
            stringUuidGenerator,
            userPropertyService,
            new GroupApiService14(
              nodeFactRepository,
              groupRead.repository,
              groupWrite.repository,
              propertiesRepository,
              propertiesService,
              stringUuidGenerator,
              asyncDeploymentAgent,
              workflowLevelService,
              queryParser,
              queryProcessor
            ),
            complianceAPIService
          ),
          new DirectiveApi(
            zioJsonExtractor,
            stringUuidGenerator,
            new DirectiveApiService14(
              directiveRead.repository,
              configurationRepository,
              directiveWrite.repository,
              stringUuidGenerator,
              asyncDeploymentAgent,
              workflowLevelService,
              directiveEditorService,
              techniqueRepositoryImpl,
              complianceAPIService
            )
          ),
          new NodeApi(
            zioJsonExtractor,
            propertiesService,
            new NodeApiService(
              nodeFactRepository,
              propertiesRepository,
              roAgentRunsRepository,
              stringUuidGenerator,
              newNodeManagerImpl,
              removeNodeServiceImpl,
              zioJsonExtractor,
              reportingService,
              queryProcessor,
              inventoryQueryChecker,
              () => configService.rudder_global_policy_mode().toBox,
              RUDDER_RELAY_API,
              scoreService,
              instanceIdService
            ),
            userPropertyService,
            new NodeApiInheritedProperties(propertiesRepository),
            stringUuidGenerator,
            complianceAPIService
          ),
          new ParameterApi(zioJsonExtractor, parameterApiService14),
          new SettingsApi(
            configService,
            asyncDeploymentAgent,
            stringUuidGenerator,
            policyServerManagementService,
            nodeFactRepository,
            zioJsonExtractor
          ),
          new TechniqueApi(
            new TechniqueAPIService14(
              directiveRead.repository,
              gitParseTechniqueLibrary,
              ncfTechniqueReader,
              techniqueSerializer,
              techniqueCompiler
            ),
            techniqueWrite.repository,
            techniqueCategoryWrite.repository,
            ncfTechniqueReader,
            techniqueRepository,
            techniqueSerializer,
            stringUuidGenerator,
            userPropertyService,
            resourceFileService,
            tenantCheckLogic,
            RUDDER_GIT_ROOT_CONFIG_REPO
          ),
          new RuleApi(
            zioJsonExtractor,
            ruleApiService13,
            stringUuidGenerator,
            complianceAPIService
          ),
          new SystemApi(
            systemApiService11,
            systemApiService13,
            systemInfoService
          ),
          new UserManagementApiImpl(
            userRepository,
            rudderUserListProvider,
            new UserManagementService(
              userRepository,
              rudderUserListProvider,
              passwordEncoderDispatcher,
              UserFileProcessing.getUserResourceFile()
            ),
            tenantService,
            totpService,
            () => authenticationProviders.getProviderProperties().view.mapValues(_.providerRoleExtension).toMap,
            () => authenticationProviders.getConfiguredProviders().map(_.name).toSet
          ),
          new ApiAccountApi(
            new ApiAccountApiServiceV1(
              roApiAccountRepository,
              woApiAccountRepository,
              ApiAccountMapping.build(stringUuidGenerator, tokenGenerator),
              stringUuidGenerator,
              userService
            )
          ),
          new InventoryApi(inventoryWatcher, better.files.File(INVENTORY_DIR_INCOMING)),
          new PluginApi(pluginSettingsService, pluginSystemService, PluginsInfo.pluginJsonInfos.succeed),
          new PluginInternalApi(pluginSystemService),
          new RecentChangesAPI(recentChangesService, ruleRead.repository),
          new RulesInternalApi(ruleInternalApiService, ruleApiService13),
          new GroupsInternalApi(groupInternalApiService),
          new CampaignApi(
            campaignRepo,
            campaignSerializer,
            campaignEventRepo,
            mainCampaignService,
            stringUuidGenerator
          ),
          new HookApi(hookApiService),
          archiveApi,
          new ScoreApiImpl(scoreService),
          eventLogApi,
          quicksearchApi,
          otpApi
          // info api must be resolved latter, because else it misses plugin apis !
        )
      }

      val api = new LiftHandler(
        apiDispatcher,
        SupportedApiVersion.apiVersions,
        new AclApiAuthorization(LiftApiProcessingLogger, userService, () => apiAuthorizationLevelService.aclEnabled),
        None
      )
      apiModules.foreach(module => api.addModules(module.getLiftEndpoints()))

    }

    lazy val asyncWorkflowInfo = new AsyncWorkflowInfo
    lazy val configService: ReadConfigService & UpdateConfigService = {
      new GenericConfigService(
        RudderProperties.config,
        new LdapConfigRepository(rudderDit, rwLdap, ldapEntityMapper, eventLogRepository, stringUuidGenerator),
        asyncWorkflowInfo,
        workflowLevelService
      )
    }

    lazy val recentChangesService = new CachedNodeChangesServiceImpl(
      new NodeChangesServiceImpl(reportsRepository),
      () => configService.rudder_compute_changes().toBox,
      RUDDER_LATEST_CHANGES_CACHE_DELAY
    )

    //////////////////////////////////////////////////////////////////////////////////////////
    //////////////////////////////////////////////////////////////////////////////////////////

    //
    // Concrete implementation.
    // They are private to that object, and they can refer to other
    // private implementation as long as they conform to interface.
    //

    lazy val gitParseTechniqueLibrary = new GitParseTechniqueLibrary(
      techniqueParser,
      gitConfigRepo,
      gitRevisionProvider,
      "techniques",
      "metadata.xml"
    )
    lazy val configurationRepository  = new ConfigurationRepositoryImpl(
      directiveRead.repository,
      techniqueRepository,
      ruleRead.repository,
      groupRead.repository,
      parseActiveTechniqueLibrary,
      gitParseTechniqueLibrary,
      parseRules,
      parseGroupLibrary
    )

    /////////////////////////////////////////////////////////////////////
    //// everything was private
    ////////////////////////////////////////////////////////////////////

    lazy val roLDAPApiAccountRepository = new RoLDAPApiAccountRepository(
      rudderDitImpl,
      roLdap,
      ldapEntityMapper,
      ApiAuthorization.allAuthz.acl, // for system token
      SystemToken(systemTokenSecret.toHash())
    )
    lazy val roApiAccountRepository: RoApiAccountRepository = roLDAPApiAccountRepository

    lazy val woLDAPApiAccountRepository = new WoLDAPApiAccountRepository(
      rudderDitImpl,
      rwLdap,
      ldapEntityMapper,
      ldapDiffMapper,
      logRepository,
      personIdentServiceImpl
    )
    lazy val woApiAccountRepository: WoApiAccountRepository = woLDAPApiAccountRepository

    lazy val ruleApplicationStatusImpl: RuleApplicationStatusService = new RuleApplicationStatusServiceImpl()
    lazy val ruleApplicationStatus = ruleApplicationStatusImpl
    lazy val propertyEngineServiceImpl: PropertyEngineService = new PropertyEngineServiceImpl(
      List.empty
    )
    lazy val propertyEngineService = propertyEngineServiceImpl

    def DN(rdn: String, parent: DN) = new DN(new RDN(rdn), parent)
    lazy val LDAP_BASEDN                      = new DN("cn=rudder-configuration")
    lazy val LDAP_INVENTORIES_BASEDN          = DN("ou=Inventories", LDAP_BASEDN)
    lazy val LDAP_INVENTORIES_SOFTWARE_BASEDN = LDAP_INVENTORIES_BASEDN

    lazy val acceptedNodesDitImpl: InventoryDit = new InventoryDit(
      DN("ou=Accepted Inventories", LDAP_INVENTORIES_BASEDN),
      LDAP_INVENTORIES_SOFTWARE_BASEDN,
      "Accepted inventories"
    )
    lazy val acceptedNodesDit = acceptedNodesDitImpl
    lazy val pendingNodesDitImpl: InventoryDit = new InventoryDit(
      DN("ou=Pending Inventories", LDAP_INVENTORIES_BASEDN),
      LDAP_INVENTORIES_SOFTWARE_BASEDN,
      "Pending inventories"
    )
    lazy val pendingNodesDit = pendingNodesDitImpl
    lazy val rudderDitImpl: RudderDit = new RudderDit(DN("ou=Rudder", LDAP_BASEDN))
    lazy val rudderDit = rudderDitImpl
    lazy val nodeDitImpl: NodeDit = new NodeDit(LDAP_BASEDN)
    lazy val nodeDit = nodeDitImpl
    lazy val inventoryDitService: InventoryDitService =
      new InventoryDitServiceImpl(pendingNodesDitImpl, acceptedNodesDitImpl)
    lazy val stringUuidGenerator: StringUuidGenerator = new StringUuidGeneratorImpl
    lazy val systemVariableSpecService = new SystemVariableSpecServiceImpl()
    lazy val ldapEntityMapper: LDAPEntityMapper =
      new LDAPEntityMapper(rudderDitImpl, nodeDitImpl, queryRawParser, inventoryMapper)

    ///// items serializer - service that transforms items to XML /////
    lazy val ruleSerialisation:                    RuleSerialisation                    = new RuleSerialisationImpl(
      Constants.XML_CURRENT_FILE_FORMAT.toString
    )
    lazy val ruleCategorySerialisation:            RuleCategorySerialisation            = new RuleCategorySerialisationImpl(
      Constants.XML_CURRENT_FILE_FORMAT.toString
    )
    lazy val rootSectionSerialisation:             SectionSpecWriter                    = new SectionSpecWriterImpl()
    lazy val activeTechniqueCategorySerialisation: ActiveTechniqueCategorySerialisation =
      new ActiveTechniqueCategorySerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val activeTechniqueSerialisation:         ActiveTechniqueSerialisation         =
      new ActiveTechniqueSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val directiveSerialisation:               DirectiveSerialisation               =
      new DirectiveSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val nodeGroupCategorySerialisation:       NodeGroupCategorySerialisation       =
      new NodeGroupCategorySerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val nodeGroupSerialisation:               NodeGroupSerialisation               =
      new NodeGroupSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val deploymentStatusSerialisation:        DeploymentStatusSerialisation        =
      new DeploymentStatusSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val globalParameterSerialisation:         GlobalParameterSerialisation         =
      new GlobalParameterSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val apiAccountSerialisation:              APIAccountSerialisation              =
      new APIAccountSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val propertySerialization:                GlobalPropertySerialisation          =
      new GlobalPropertySerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    lazy val changeRequestChangesSerialisation:    ChangeRequestChangesSerialisation    = {
      new ChangeRequestChangesSerialisationImpl(
        Constants.XML_CURRENT_FILE_FORMAT.toString,
        nodeGroupSerialisation,
        directiveSerialisation,
        ruleSerialisation,
        globalParameterSerialisation,
        techniqueRepositoryImpl,
        rootSectionSerialisation
      )
    }

    lazy val eventLogFactory = new EventLogFactoryImpl(
      ruleSerialisation,
      directiveSerialisation,
      nodeGroupSerialisation,
      activeTechniqueSerialisation,
      globalParameterSerialisation,
      apiAccountSerialisation,
      propertySerialization,
      new SecretSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString),
      new EditorTechniqueXmlSerialisationImpl(Constants.XML_CURRENT_FILE_FORMAT.toString)
    )
    lazy val pathComputer    = new PathComputerImpl(
      Constants.NODE_PROMISES_PARENT_DIR_BASE,
      Constants.NODE_PROMISES_PARENT_DIR,
      RUDDER_DIR_BACKUP
    )

    /*
     * For now, we don't want to query server other
     * than the accepted ones.
     */
    lazy val getSubGroupChoices = new DefaultSubGroupComparatorRepository(groupRead.repository)
    lazy val nodeQueryData      = new NodeQueryCriteriaData(() => getSubGroupChoices, instanceIdService)
    lazy val ditQueryDataImpl   = new DitQueryData(acceptedNodesDitImpl, nodeDit, rudderDit, nodeQueryData)
    lazy val queryParser        = CmdbQueryParser.jsonStrictParser(Map.empty[String, ObjectCriterion] ++ ditQueryDataImpl.criteriaMap)
    lazy val queryRawParser     = CmdbQueryParser.jsonRawParser(Map.empty[String, ObjectCriterion] ++ ditQueryDataImpl.criteriaMap)
    lazy val inventoryMapper: InventoryMapper =
      new InventoryMapper(inventoryDitService, pendingNodesDitImpl, acceptedNodesDitImpl)

    lazy val ldapDiffMapper = new LDAPDiffMapper(ldapEntityMapper, queryRawParser)

    lazy val activeTechniqueCategoryUnserialisation = new ActiveTechniqueCategoryUnserialisationImpl
    lazy val activeTechniqueUnserialisation         = new ActiveTechniqueUnserialisationImpl
    lazy val directiveUnserialisation               = new DirectiveUnserialisationImpl
    lazy val nodeGroupCategoryUnserialisation       = new NodeGroupCategoryUnserialisationImpl
    lazy val nodeGroupUnserialisation               = new NodeGroupUnserialisationImpl(queryParser)
    lazy val ruleUnserialisation                    = new RuleUnserialisationImpl
    lazy val ruleCategoryUnserialisation            = new RuleCategoryUnserialisationImpl
    lazy val globalParameterUnserialisation         = new GlobalParameterUnserialisationImpl
    lazy val changeRequestChangesUnserialisation    = new ChangeRequestChangesUnserialisationImpl(
      nodeGroupUnserialisation,
      directiveUnserialisation,
      ruleUnserialisation,
      globalParameterUnserialisation,
      techniqueRepository,
      new SectionSpecParser(variableSpecParser, validateReporting = false)
    )

    lazy val eventLogDetailsServiceImpl = new EventLogDetailsServiceImpl(
      queryParser,
      new DirectiveUnserialisationImpl,
      new NodeGroupUnserialisationImpl(queryParser),
      new RuleUnserialisationImpl,
      new ActiveTechniqueUnserialisationImpl,
      new DeploymentStatusUnserialisationImpl,
      new GlobalParameterUnserialisationImpl,
      new ApiAccountUnserialisationImpl,
      new SecretUnserialisationImpl,
      new EditorTechniqueXmlUnserialisationImpl
    )

    //////////////////////////////////////////////////////////
    //  non success services that could perhaps be
    //////////////////////////////////////////////////////////

    // => rwLdap is only used to repair an error, that could be repaired elsewhere.

    // => because of systemVariableSpecService
    // metadata.xml parser

    lazy val variableSpecParser = new VariableSpecParser
    lazy val sectionSpecParser  = new SectionSpecParser(variableSpecParser)
    lazy val techniqueParser    = {
      new TechniqueParser(variableSpecParser, sectionSpecParser, systemVariableSpecService)
    }

    lazy val userPropertyServiceImpl = new StatelessUserPropertyService(
      configService.rudder_ui_changeMessage_enabled,
      configService.rudder_ui_changeMessage_mandatory,
      configService.rudder_ui_changeMessage_explanation
    )
    lazy val userPropertyService: UserPropertyService = userPropertyServiceImpl

    ////////////////////////////////////
    //  non success services
    ////////////////////////////////////

    ///// end /////

    lazy val logRepository                = {
      val eventLogRepo = new EventLogJdbcRepository(doobie, eventLogFactory, tenantCheckLogic)
      techniqueRepositoryImpl.registerCallback(
        new LogEventOnTechniqueReloadCallback(
          "LogEventTechnique",
          100, // must be before most of other

          eventLogRepo
        )
      )
      eventLogRepo
    }
    lazy val eventLogRepository           = logRepository
    lazy val inventoryLogEventServiceImpl = new InventoryEventLogServiceImpl(logRepository)
    lazy val gitConfigRepo                = BootProgress.step(BootPhase.Git, "open configuration git repository") {
      GitRepositoryProviderImpl
        .make(RUDDER_GIT_ROOT_CONFIG_REPO)
        .runOrDie(err => new RuntimeException(s"Error when creating git configuration repository: " + err.fullMsg))
    }
    lazy val gitConfigRepoGC              = GitGC.make(gitConfigRepo, RUDDER_GIT_GC)
    lazy val gitRevisionProviderImpl      = {
      new LDAPGitRevisionProvider(rwLdap, rudderDitImpl, gitConfigRepo, RUDDER_TECHNIQUELIBRARY_GIT_REFS_PATH)
    }
    lazy val gitRevisionProvider: GitRevisionProvider = gitRevisionProviderImpl

    lazy val techniqueReader: TechniqueReader = {
      // find the relative path from gitConfigRepo to the ptlib root
      val gitSlash = new File(RUDDER_GIT_ROOT_CONFIG_REPO).getPath + "/"
      if (!RUDDER_DIR_TECHNIQUES.startsWith(gitSlash)) {
        ApplicationLogger.error(
          "The Technique library root directory must be a sub-directory of '%s', but it is configured to be: '%s'".format(
            RUDDER_GIT_ROOT_CONFIG_REPO,
            RUDDER_DIR_TECHNIQUES
          )
        )
        throw new RuntimeException(
          "The Technique library root directory must be a sub-directory of '%s', but it is configured to be: '%s'".format(
            RUDDER_GIT_ROOT_CONFIG_REPO,
            RUDDER_DIR_TECHNIQUES
          )
        )
      }

      // create a demo default-directive-names.conf if none exists
      val defaultDirectiveNames = new File(RUDDER_DIR_TECHNIQUES, "default-directive-names.conf")
      if (!defaultDirectiveNames.exists) {
        FileUtils.writeStringToFile(
          defaultDirectiveNames,
          """
            |#
            |# This file contains the default name that a directive gets in Rudder UI creation pop-up.
            |# The file format is a simple key=value file, with key being the techniqueName
            |# or techniqueName/version and the value being the name to use.
            |# An empty value will lead to an empty default name.
            |# For a new Directive, we will try to lookup "TechniqueName/version" and if not
            |# available "TechniqueName" from this file. If neither key is available, the
            |# pop-up will use the actual Technique name as default.
            |# Don't forget to commit the file to have modifications seen by Rudder.
            |#
            |
            |# Default pattern for new directive from "userManagement" technique:
            |userManagement=User: <name> Login: <login>
            |# For userManagement version 2.0, prefer that pattern in new Directives:
            |userManagement/2.0: User 2.0 [LOGIN]
            |""".stripMargin,
          RUDDER_CHARSET.value
        )
      }

      val relativePath = RUDDER_DIR_TECHNIQUES.substring(gitSlash.size, RUDDER_DIR_TECHNIQUES.size)
      new GitTechniqueReader(
        techniqueParser,
        gitRevisionProviderImpl,
        gitConfigRepo,
        "metadata.xml",
        "category.xml",
        Some(relativePath),
        "default-directive-names.conf"
      )
    }

    lazy val roLdap                   = {
      new ROPooledSimpleAuthConnectionProvider(
        host = LDAP_HOST,
        port = LDAP_PORT,
        authDn = LDAP_AUTHDN,
        authPw = LDAP_AUTHPW,
        poolSize = LDAP_MAX_POOL_SIZE,
        createIfNecessary = LDAP_CREATE_IF_NECESSARY,
        minimumAvailableConnectionGoal = LDAP_MINIMUM_AVAILABLE_CONNECTION_GOAL,
        maxWaitTime = LDAP_MAX_WAIT_TIME,
        maxConnectionAge = LDAP_MAX_CONNECTION_AGE,
        minDisconnectInterval = LDAP_MIN_DISCONNECT_INTERVAL
      )
    }
    lazy val roLDAPConnectionProvider = roLdap
    lazy val rwLdap                   = {

      // execute pre connection checks before anything else. Both here and in the other connection to ensure it's
      // executed before everything.
      earlyChecks.initialize()

      val rwLdap = new RWPooledSimpleAuthConnectionProvider(
        host = LDAP_HOST,
        port = LDAP_PORT,
        authDn = LDAP_AUTHDN,
        authPw = LDAP_AUTHPW,
        poolSize = LDAP_MAX_POOL_SIZE,
        createIfNecessary = LDAP_CREATE_IF_NECESSARY,
        minimumAvailableConnectionGoal = LDAP_MINIMUM_AVAILABLE_CONNECTION_GOAL,
        maxWaitTime = LDAP_MAX_WAIT_TIME,
        maxConnectionAge = LDAP_MAX_CONNECTION_AGE,
        minDisconnectInterval = LDAP_MIN_DISCONNECT_INTERVAL
      )

      // a sequence and migration that should be executed as soon as we have a connection, and
      // before other services are init, because perhaps they will need the changes here.
      val earlyLdapChecks = new SequentialImmediateBootStrapChecks(
        "early LDAP checks",
        BootstrapLogger.Early.LDAP,
        new CheckLdapConnection(rwLdap),
        new CheckAddSpecialNodeGroupsDescription(rwLdap),
        new CheckLibraryObjectsTag(new LibraryObjectsTagMigration(rwLdap, rudderDit)),
        new CheckRemoveRuddercSetting(rwLdap),
        new RemoveDeletedInventoryBranch(rwLdap)
      )

      earlyLdapChecks.checks()

      rwLdap
    }

    // query processor for accepted nodes
    lazy val queryProcessor = new NodeFactQueryProcessor(
      nodeFactRepository,
      new DefaultSubGroupComparatorRepository(groupRead.repository),
      deprecated.internalAcceptedQueryProcessor,
      AcceptedInventory
    )

    // we need a roLdap query checker for nodes in pending
    lazy val inventoryQueryChecker = new NodeFactQueryProcessor(
      nodeFactRepository,
      new DefaultSubGroupComparatorRepository(groupRead.repository),
      deprecated.internalPendingQueryProcessor,
      PendingInventory
    )

    lazy val dynGroupServiceImpl = new DynGroupServiceImpl(rudderDitImpl, roLdap, ldapEntityMapper)

    lazy val pendingNodeCheckGroup = new CheckPendingNodeInDynGroups(inventoryQueryChecker)

    lazy val unitRefuseGroup: UnitRefuseInventory =
      new RefuseGroups("refuse_node:delete_id_in_groups", groupRead.repository, groupWrite.repository)

    lazy val acceptHostnameAndIp: UnitCheckAcceptInventory = new AcceptHostnameAndIp(
      "accept_new_server:check_hostname_unicity",
      queryProcessor,
      ditQueryDataImpl,
      configService.node_accept_duplicated_hostname()
    )

    lazy val defaultStateAndPolicyMode = new DefaultStateAndPolicyMode(
      "accept_new_node:setup_default_settings",
      nodeFactRepository,
      configService.rudder_node_onaccept_default_policy_mode(),
      configService.rudder_node_onaccept_default_state()
    )

    lazy val nodeGridImpl = new NodeGrid(roAgentRunsRepository, nodeFactRepository, configService)

    // archive import/rollback and per-item rollback rewrite the same git repo: they share one semaphore
    lazy val archiveSemaphore: Semaphore = Semaphore.make(1).runNow
    lazy val modificationService      = new ModificationService(gitModificationRepository, itemArchiveManagerImpl)
    lazy val eventLogService          = new EventLogServiceImpl(eventLogRepository)
    lazy val eventListDisplayerImpl   = new EventListDisplayer(eventLogService, staticResourceRewrite)
    lazy val eventLogDetailsGenerator = new EventLogDetailsGenerator(
      eventLogDetailsServiceImpl,
      groupRead.repository,
      nodeFactRepository,
      ruleCategoryRead.repository,
      modificationService,
      linkUtil,
      diffDisplayer
    )

    lazy val databaseManagerImpl = new DatabaseManagerImpl(reportsRepositoryImpl, updateExpectedRepo)

    lazy val inventoryHistoryJdbcRepository = new InventoryHistoryJdbcRepository(doobie)

    lazy val personIdentServiceImpl: PersonIdentService = new TrivialPersonIdentService
    lazy val personIdentService = personIdentServiceImpl

    lazy val roParameterServiceImpl = new RoParameterServiceImpl(globalPropertyRead.repository)

    ///// items archivers - services that allows to transform items to XML and save then on a Git FS /////
    lazy val gitModificationRepository = new GitModificationRepositoryImpl(doobie)

    /**
     * The item archivers are grouped in an object rather than declared as `lazy val`
     * (same motive as [[ApiInit]] to avoid JVM limit of parameters, see https://issues.rudder.io/issues/26416)
     */
    object GitArchiversInit {
      lazy val gitRuleArchiver:                    GitRuleArchiver                    = new GitRuleArchiverImpl(
        gitConfigRepo,
        ruleSerialisation,
        rulesDirectoryName,
        prettyPrinter,
        gitModificationRepository,
        RUDDER_CHARSET.name,
        RUDDER_GROUP_OWNER_CONFIG_REPO
      )
      lazy val gitRuleCategoryArchiver:            GitRuleCategoryArchiver            = new GitRuleCategoryArchiverImpl(
        gitConfigRepo,
        ruleCategorySerialisation,
        ruleCategoriesDirectoryName,
        prettyPrinter,
        gitModificationRepository,
        RUDDER_CHARSET.name,
        "category.xml",
        RUDDER_GROUP_OWNER_CONFIG_REPO
      )
      lazy val gitActiveTechniqueCategoryArchiver: GitActiveTechniqueCategoryArchiver = {
        new GitActiveTechniqueCategoryArchiverImpl(
          gitConfigRepo,
          activeTechniqueCategorySerialisation,
          userLibraryDirectoryName,
          prettyPrinter,
          gitModificationRepository,
          RUDDER_CHARSET.name,
          "category.xml",
          RUDDER_GROUP_OWNER_CONFIG_REPO
        )
      }
      lazy val gitActiveTechniqueArchiver:         GitActiveTechniqueArchiverImpl     = new GitActiveTechniqueArchiverImpl(
        gitConfigRepo,
        activeTechniqueSerialisation,
        userLibraryDirectoryName,
        prettyPrinter,
        gitModificationRepository,
        Buffer(),
        RUDDER_CHARSET.name,
        "activeTechniqueSettings.xml",
        RUDDER_GROUP_OWNER_CONFIG_REPO
      )
      lazy val gitDirectiveArchiver:               GitDirectiveArchiver               = new GitDirectiveArchiverImpl(
        gitConfigRepo,
        directiveSerialisation,
        userLibraryDirectoryName,
        prettyPrinter,
        gitModificationRepository,
        RUDDER_CHARSET.name,
        RUDDER_GROUP_OWNER_CONFIG_REPO
      )
      // only for `UpdatePiOnActiveTechniqueEvent`, see where it is registered
      lazy val gitDirectiveArchiverWithoutModId:   GitDirectiveArchiver               = new GitDirectiveArchiverImpl(
        gitConfigRepo,
        directiveSerialisation,
        userLibraryDirectoryName,
        prettyPrinter,
        gitModificationRepository,
        RUDDER_CHARSET.name,
        RUDDER_GROUP_OWNER_CONFIG_REPO
      ) with GitConfigItemRepositoryWithoutModId
      lazy val gitNodeGroupArchiver:               GitNodeGroupArchiver               = new GitNodeGroupArchiverImpl(
        gitConfigRepo,
        nodeGroupSerialisation,
        nodeGroupCategorySerialisation,
        groupLibraryDirectoryName,
        prettyPrinter,
        gitModificationRepository,
        RUDDER_CHARSET.name,
        "category.xml",
        RUDDER_GROUP_OWNER_CONFIG_REPO
      )
      lazy val gitParameterArchiver:               GitParameterArchiver               = new GitParameterArchiverImpl(
        gitConfigRepo,
        globalParameterSerialisation,
        parametersDirectoryName,
        prettyPrinter,
        gitModificationRepository,
        RUDDER_CHARSET.name,
        RUDDER_GROUP_OWNER_CONFIG_REPO
      )
    }
    ////////////// MUTEX FOR rwLdap REPOS //////////////

    lazy val uptLibReadWriteMutex    = new ZioTReentrantLock("directive-lock")
    lazy val groupLibReadWriteMutex  = new ZioTReentrantLock("group-lock")
    lazy val nodeReadWriteMutex      = new ZioTReentrantLock("node-lock")
    lazy val parameterReadWriteMutex = new ZioTReentrantLock("parameter-lock")
    lazy val ruleReadWriteMutex      = new ZioTReentrantLock("rule-lock")
    lazy val ruleCatReadWriteMutex   = new ZioTReentrantLock("rule-cat-lock")

    /*
     * We don't want to expose the storage-level (tenant-agnostic) repositories, so we build them inside
     * tenant filtered repository instance block.
     */
    lazy val directiveRead: TenantScopedRead[RoDirectiveRepository, RoLDAPDirectiveRepository] = {
      val storage = new RoLDAPDirectiveRepository(
        rudderDitImpl,
        roLdap,
        ldapEntityMapper,
        techniqueRepositoryImpl,
        uptLibReadWriteMutex
      )
      TenantScopedRead(new RoTenantDirectiveRepo(tenantCheckLogic, storage), storage)
    }

    lazy val directiveWrite: TenantScopedWrite[WoDirectiveRepository & DirectiveWriteDecider, WoLDAPDirectiveRepository] = {
      val storage = new WoLDAPDirectiveRepository(
        directiveRead.storage,
        rwLdap,
        ldapDiffMapper,
        logRepository,
        gitDirectiveArchiver,
        gitActiveTechniqueArchiver,
        gitActiveTechniqueCategoryArchiver,
        personIdentServiceImpl,
        RUDDER_AUTOARCHIVEITEMS
      )

      // re-archiving the directives is only a consequence of archiving their active technique, which does not
      // link its commits to the modification: those directives must not link theirs either, else a change on
      // the reference technique library would link a second commit to its modification, see
      // https://issues.rudder.io/issues/29500
      gitActiveTechniqueArchiver.uptModificationCallback += new UpdatePiOnActiveTechniqueEvent(
        gitDirectiveArchiverWithoutModId,
        techniqueRepositoryImpl,
        directiveRead.storage
      )

      techniqueRepositoryImpl.registerCallback(
        new SaveDirectivesOnTechniqueCallback(
          "SaveDirectivesOnTechniqueCallback",
          100,
          directiveEditorServiceImpl,
          directiveRead.storage,
          storage
        )
      )

      TenantScopedWrite(new WoTenantDirectiveRepo(tenantCheckLogic, storage, directiveRead.storage), storage)
    }

    // see the note on `directiveRead`: the storage repository only exists inside the block
    lazy val ruleRead: TenantScopedRead[RoRuleRepository, RoLDAPRuleRepository] = {
      val storage = new RoLDAPRuleRepository(rudderDitImpl, roLdap, ldapEntityMapper, ruleReadWriteMutex)
      TenantScopedRead(new RoTenantRuleRepo(tenantCheckLogic, storage), storage)
    }

    lazy val ruleWrite: TenantScopedWrite[WoRuleRepository & RuleWriteDecider, WoLDAPRuleRepository] = {
      val storage = new WoLDAPRuleRepository(
        ruleRead.storage,
        rwLdap,
        ldapDiffMapper,
        groupRead.storage,
        logRepository,
        gitRuleArchiver,
        personIdentServiceImpl,
        RUDDER_AUTOARCHIVEITEMS
      )
      TenantScopedWrite(
        new WoTenantRuleRepo(tenantCheckLogic, storage, ruleRead.storage, ruleCategoryRead.repository),
        storage
      )
    }

    // see the note on `directiveRead`: the storage repository only exists inside the block
    lazy val groupRead: TenantScopedRead[RoNodeGroupRepository, RoLDAPNodeGroupRepository] = {
      val storage = new RoLDAPNodeGroupRepository(
        rudderDitImpl,
        roLdap,
        ldapEntityMapper,
        groupLibReadWriteMutex
      )
      TenantScopedRead(new RoTenantNodeGroupRepo(tenantCheckLogic, storage, nodeFactRepository.getNodeSecurityTags()), storage)
    }

    lazy val groupWrite: TenantScopedWrite[WoNodeGroupRepository & NodeGroupWriteDecider, WoLDAPNodeGroupRepository] = {
      val storage = new WoLDAPNodeGroupRepository(
        groupRead.storage,
        rwLdap,
        ldapDiffMapper,
        logRepository,
        gitNodeGroupArchiver,
        personIdentServiceImpl,
        RUDDER_AUTOARCHIVEITEMS
      )
      TenantScopedWrite(
        new WoTenantNodeGroupRepo(
          tenantCheckLogic,
          storage,
          groupRead.storage,
          nodeFactRepository.getVisibleNodes(),
          nodeFactRepository.getNodeSecurityTags()
        ),
        storage
      )
    }

    lazy val globalPropertyRead: TenantScopedRead[RoParameterRepository, RoLDAPParameterRepository] = {
      val storage = new RoLDAPParameterRepository(
        rudderDitImpl,
        roLdap,
        ldapEntityMapper,
        parameterReadWriteMutex
      )
      TenantScopedRead(new RoTenantParameterRepo(tenantCheckLogic, storage), storage)
    }

    lazy val globalPropertyWrite: TenantScopedWrite[WoParameterRepository, WoLDAPParameterRepository] = {
      val storage = new WoLDAPParameterRepository(
        globalPropertyRead.storage,
        rwLdap,
        ldapDiffMapper,
        logRepository,
        gitParameterArchiver,
        personIdentServiceImpl,
        RUDDER_AUTOARCHIVEITEMS
      )
      TenantScopedWrite(new WoTenantParameterRepo(tenantCheckLogic, storage, globalPropertyRead.storage), storage)
    }

    lazy val itemArchiveManagerImpl = new ItemArchiveManagerImpl(
      ruleRead.repository,
      ruleWrite.repository,
      ruleCategoryRead.repository,
      directiveRead.repository,
      directiveWrite.repository,
      groupRead.repository,
      groupWrite.repository,
      globalPropertyRead.repository,
      globalPropertyWrite.repository,
      gitConfigRepo,
      gitRuleArchiver,
      gitRuleCategoryArchiver,
      gitActiveTechniqueCategoryArchiver,
      gitActiveTechniqueArchiver,
      gitNodeGroupArchiver,
      gitParameterArchiver,
      parseRules,
      parseActiveTechniqueLibrary,
      parseGlobalParameter,
      parseRuleCategories,
      importTechniqueLibrary,
      parseGroupLibrary,
      importGroupLibrary,
      importRuleCategoryLibrary,
      logRepository,
      asyncDeploymentAgentImpl,
      gitModificationRepository,
      dynGroupUpdaterService,
      archiveSemaphore,
      tenantCheckLogic
    )
    lazy val itemArchiveManager: ItemArchiveManager = itemArchiveManagerImpl

    lazy val globalComplianceModeService: ComplianceModeService   = {
      new ComplianceModeServiceImpl(() => configService.rudder_compliance_mode_name())
    }
    lazy val globalAgentRunService:       AgentRunIntervalService = {
      new AgentRunIntervalServiceImpl(
        () => configService.agent_run_interval().toBox,
        () => configService.agent_run_start_hour().toBox,
        () => configService.agent_run_start_minute().toBox,
        () => configService.agent_run_splaytime().toBox
      )
    }

    lazy val systemVariableService: SystemVariableService = new SystemVariableServiceImpl(
      systemVariableSpecService,
      psMngtService,
      instanceIdService,
      RUDDER_DIR_DEPENDENCIES,
      CFENGINE_POLICY_DISTRIBUTION_PORT,
      HTTPS_POLICY_DISTRIBUTION_PORT,
      RUDDER_DIR_SHARED_FILES_FOLDER,
      RUDDER_WEBDAV_USER,
      RUDDER_WEBDAV_PASSWORD,
      RUDDER_JDBC_URL,
      RUDDER_JDBC_USERNAME,
      RUDDER_JDBC_PASSWORD,
      RUDDER_GIT_ROOT_CONFIG_REPO,
      rudderFullVersion,
      RUDDER_SERVER_CERTIFICATE_CONFIG,
      () => configService.cfengine_server_denybadclocks().toBox,
      () => configService.relay_server_sync_method().toBox,
      () => configService.relay_server_syncpromises().toBox,
      () => configService.relay_server_syncsharedfiles().toBox,
      () => configService.cfengine_modified_files_ttl().toBox,
      () => configService.cfengine_outputs_ttl().toBox,
      () => configService.rudder_report_protocol_default().toBox
    )
    lazy val policyTemplateService: PolicyTemplateService = {
      ApplicationLogger.info(s"Policy template engine: '${RUDDER_POLICY_TEMPLATE_ENGINE.entryName}'")
      RUDDER_POLICY_TEMPLATE_ENGINE match {
        case PolicyTemplateEngine.StringTemplate => new StringTemplatePolicyTemplateService(new FillTemplatesService())
        case PolicyTemplateEngine.Fastparse      => new FastparsePolicyTemplateService()
      }
    }
    lazy val rudderCf3PromisesFileWriterService = {
      val nodeConfigurationLogger = NodeConfigurationLogger.make(RUDDER_DEBUG_NODE_CONFIGURATION_PATH).runNow

      new PolicyWriterServiceImpl(
        techniqueRepositoryImpl,
        pathComputer,
        nodeConfigurationLogger,
        new PrepareTemplateVariablesImpl(
          techniqueRepositoryImpl,
          systemVariableSpecService,
          new BuildBundleSequence(systemVariableSpecService, writeAllAgentSpecificFiles),
          agentRegister
        ),
        policyTemplateService,
        writeAllAgentSpecificFiles,
        HOOKS_D,
        HOOKS_IGNORE_SUFFIXES,
        RUDDER_CHARSET.value,
        RUN_WITH_SUDO_HOOKS
      )
    }

    // Copy the tenants in LDAP from FS values.
    // The raw storage repositories on purpose: the copy is a system task and must not be filtered nor
    // subjected to the write law.
    lazy val techniqueLibraryTenantSync = new TechniqueLibraryTenantSync(
      directiveRead.storage,
      directiveWrite.storage,
      techniqueRepository
    )

    // must be here because of circular dependency if in techniqueRepository
    techniqueRepositoryImpl.registerCallback(
      new TechniqueAcceptationUpdater(
        "UpdatePTAcceptationDatetime",
        50,
        directiveRead.repository,
        directiveWrite.repository,
        techniqueRepository,
        techniqueLibraryTenantSync
      )
    )

    lazy val techniqueRepositoryImpl = {
      // that constructor reads the whole technique library from git
      BootProgress.step(BootPhase.Git, "read technique library") {
        val service = new TechniqueRepositoryImpl(
          techniqueReader,
          Seq(),
          stringUuidGenerator
        )
        service
      }
    }
    lazy val techniqueRepository: TechniqueRepository = techniqueRepositoryImpl
    lazy val updateTechniqueLibrary: UpdateTechniqueLibrary = techniqueRepositoryImpl
    lazy val interpolationCompiler = new InterpolatedValueCompilerImpl(propertyEngineService)
    lazy val typeParameterService: PlugableParameterTypeService = new PlugableParameterTypeService()
    lazy val ruleValService:       RuleValService               = new RuleValServiceImpl(interpolationCompiler)

    lazy val psMngtService: PolicyServerManagementService = new PolicyServerManagementServiceImpl(
      rwLdap,
      rudderDit,
      eventLogRepository,
      groupRead.repository,
      groupWrite.repository,
      directiveWrite.repository,
      ruleRead.repository,
      ruleWrite.repository
    )
    lazy val policyServerManagementService  = psMngtService
    lazy val ruleValGeneratedHookService    = new RuleValGeneratedHookService()
    lazy val policyGenerationDynGroupUpdate = new PolicyGenerationUpdateDynGroupImpl(() =>
      configService.rudder_generation_compute_dyngroups()
    )
    lazy val policyGenerationHookService    = new PolicyGenerationHookServiceImpl(
      HOOKS_D,
      HOOKS_IGNORE_SUFFIXES,
      UPDATED_NODE_IDS_COMPABILITY,
      RUN_WITH_SUDO_HOOKS
    )
    lazy val deploymentService              = {
      val writeCertificate        = new WriteCertificatesPemServiceImpl(
        new WriteNodeCertificatesPemImpl(Some(RUDDER_RELAY_RELOAD), RUN_WITH_SUDO_HOOKS),
        better.files.File("/var/rudder/lib/ssl/shared/allnodescerts.pem")
      )
      val buildNodeContext        = new NodeContextBuilderImpl(interpolationCompiler, systemVariableService)
      val fetchAllInfoServiceImpl = new FetchAllInfoServiceImpl(
        ruleRead.repository,
        nodeFactRepository,
        configurationRepository,
        groupRead.repository,
        globalPropertyRead.repository,
        globalAgentRunService,
        propertiesRepository,
        globalComplianceModeService,
        nodeConfigurationHashRepo,
        ruleValService,
        ruleApplicationStatusImpl,
        buildNodeContext,
        writeCertificate,
        ruleValGeneratedHookService,
        new com.normation.rudder.schedule.CampaignScheduleRepository(campaignRepo),
        directiveScheduleManagement,
        () => configService.rudder_featureSwitch_directiveScriptEngine(),
        () => configService.rudder_global_policy_mode(),
        () => configService.rudder_generation_max_parallelism(),
        () => configService.rudder_generation_js_timeout(),
        () => configService.rudder_generation_continue_on_error()
      )
      new PolicyGenerationServiceImpl(
        nodeConfigurationHashRepo,
        updateExpectedRepo,
        findNewNodeStatusReports,
        rudderCf3PromisesFileWriterService,
        cachedNodeConfigurationService,
        BuildNodeConfiguration,
        ruleValGeneratedHookService,
        policyGenerationDynGroupUpdate,
        fetchAllInfoServiceImpl,
        policyGenerationHookService,
        UPDATED_NODE_IDS_PATH,
        GENERATION_FAILURE_MSG_PATH,
        POSTGRESQL_IS_LOCAL
      )
    }

    lazy val policyGenerationBootGuard = zio.Promise.make[Nothing, Unit].runNow

    lazy val asyncDeploymentAgentImpl: AsyncDeploymentActor = {
      val agent = new AsyncDeploymentActor(
        deploymentService,
        eventLogDeploymentServiceImpl,
        deploymentStatusSerialisation,
        () => configService.rudder_generation_delay(),
        () => configService.rudder_generation_trigger(),
        policyGenerationBootGuard
      )
      techniqueRepositoryImpl.registerCallback(
        new DeployOnTechniqueCallback("DeployOnPTLibUpdate", 1000, agent)
      )
      agent
    }
    lazy val asyncDeploymentAgent = asyncDeploymentAgentImpl

    lazy val newNodeManagerImpl = {

      // the sequence of unit process to accept a new inventory
      val unitAcceptors = {
        acceptHostnameAndIp :: defaultStateAndPolicyMode ::
        Nil
      }

      // the sequence of unit process to refuse a new inventory
      val unitRefusors = {
        unitRefuseGroup ::
        Nil
      }
      val hooksRunner  = new NewNodeManagerHooksImpl(nodeFactRepository, HOOKS_D, HOOKS_IGNORE_SUFFIXES, RUN_WITH_SUDO_HOOKS)

      val composedManager = new ComposedNewNodeManager[Unit](
        nodeFactRepository,
        tenantCheckLogic,
        unitAcceptors,
        unitRefusors,
        hooksRunner
      )
      val listNodes       = new FactListNewNodes(nodeFactRepository)

      new NewNodeManagerImpl[Unit](
        composedManager,
        listNodes
      )
    }

    /// score ///

    lazy val globalScoreRepository = new GlobalScoreRepositoryImpl(doobie, RUDDER_JDBC_BATCH_MAX_SIZE)
    lazy val scoreRepository       = new ScoreRepositoryImpl(doobie, RUDDER_JDBC_BATCH_MAX_SIZE)
    lazy val scoreService          = new ScoreServiceImpl(globalScoreRepository, scoreRepository, nodeFactRepository)
    lazy val scoreServiceManager: ScoreServiceManager = new ScoreServiceManager(scoreService)

    // these three are one deferred effect and not three, because they depend on each other:
    // registering a handler asks whether the nodes already have its score, and it reads that from
    // the cache the two first ones fill. As separate effects they run in parallel, the check sees
    // an empty cache, and every handler replays its init events at every boot - which is exactly
    // what the check is there to avoid.
    deferredEffects.append(
      BootProgress.stepZIO(BootPhase.Services, "load global score cache")(scoreService.initGlobalScores()) *>
      BootProgress.stepZIO(BootPhase.Services, "load score details cache")(scoreService.initScoreDetails()) *>
      BootProgress.stepZIO(BootPhase.Services, "init system update score handler")(
        scoreServiceManager.registerHandler(new SystemUpdateScoreHandler(nodeFactRepository))
      )
    )

    /////// reporting ///////

    lazy val nodeConfigurationHashRepo: NodeConfigurationHashRepository = {
      val x = new FileBasedNodeConfigurationHashRepository(FileBasedNodeConfigurationHashRepository.defaultHashesPath)
      x.init
      x
    }

    lazy val findNewNodeStatusReports: FindNewNodeStatusReports = new FindNewNodeStatusReportsImpl(
      findExpectedRepo,
      cachedNodeConfigurationService,
      reportsRepository,
      roAgentRunsRepository,
      nodeFactRepository,
      nodeStatusReportRepository,
      () => globalComplianceModeService.getGlobalComplianceMode,
      RUDDER_JDBC_BATCH_MAX_SIZE
    )

    // we need to expose impl at that level to call `.init()` in bootstrap checks
    lazy val nodeStatusReportRepository: NodeStatusReportRepositoryImpl = {
      /*
       * We added the table in Rudder 8.2, and so for migration, we need a bit of
       * logic to check if we init compliance from table or from runs, see: LoadNodeComplianceCache.
       * And so, we are for initing it to empty here.
       * In Rudder 9.0, we will be able to remove the bootstrap check and just use
       * `NodeStatusReportRepositoryImpl.make`.
       */
      (for {
        x <- Ref.make(Map[NodeId, NodeStatusReport]())
        s  = new JdbcNodeStatusReportStorage(doobie, RUDDER_JDBC_BATCH_MAX_SIZE)
      } yield new NodeStatusReportRepositoryImpl(s, x, nodeFactRepository)).runNow
    }

    lazy val computeNodeStatusReportService: ComputeNodeStatusReportService & HasNodeStatusReportUpdateHook = {
      new ComputeNodeStatusReportServiceImpl(
        nodeFactRepository,
        nodeStatusReportRepository,
        findNewNodeStatusReports,
        new NodePropertyBasedComplianceExpirationService(
          propertiesRepository,
          NodePropertyBasedComplianceExpirationService.PROP_NAME,
          NodePropertyBasedComplianceExpirationService.PROP_SUB_NAME
        ),
        Ref.make(Chunk[NodeStatusReportUpdateHook](new ScoreNodeStatusReportUpdateHook(scoreServiceManager))).runNow,
        RUDDER_JDBC_BATCH_MAX_SIZE
      )
    }

    // to avoid a StackOverflowError, we set the compliance cache once it's ready,
    // and can construct the nodeConfigurationService without the compliance cache
    cachedNodeConfigurationService.addHook(computeNodeStatusReportService)

    lazy val reportingService: ReportingService = new ReportingServiceImpl(nodeStatusReportRepository)

    lazy val pgIn                  = new PostgresqlInClause(70)
    lazy val findExpectedRepo      = new FindExpectedReportsJdbcRepository(doobie, pgIn, RUDDER_JDBC_BATCH_MAX_SIZE)
    lazy val updateExpectedRepo    = new UpdateExpectedReportsJdbcRepository(doobie, pgIn, RUDDER_JDBC_BATCH_MAX_SIZE)
    lazy val reportsRepositoryImpl = new ReportsJdbcRepository(doobie, nodeFactRepository)
    lazy val reportsRepository     = reportsRepositoryImpl
    lazy val dataSourceProvider    = new RudderDatasourceProvider(
      RUDDER_JDBC_DRIVER,
      RUDDER_JDBC_URL,
      RUDDER_JDBC_USERNAME,
      RUDDER_JDBC_PASSWORD,
      RUDDER_JDBC_MAX_POOL_SIZE,
      JDBC_GET_CONNECTION_TIMEOUT.asScala
    )
    lazy val doobie                = {
      // execute pre connection checks before anything else. Both here and in the other connection to ensure it's
      // executed before everything.
      earlyChecks.initialize()

      val doobie = new Doobie(dataSourceProvider.datasource)

      // a sequence and migration that should be executed as soon as we have a connection, and
      // before other services are init, because perhaps they will need the changes here.
      val earlyDbChecks = new SequentialImmediateBootStrapChecks(
        "early PostgreSQL checks",
        BootstrapLogger.Early.DB,
        new CheckPostgreConnection(dataSourceProvider),
        new CreateTableNodeFacts(doobie),
        new CreateTableUsersTotp(doobie),
        new CheckTableScore(doobie),
        new CheckTableUsers(doobie),
        new CheckTableNodeLastCompliance(doobie),
        new MigrateEventLogEnforceSchema(doobie),
        new MigrateEventLogAddSecurityTag(doobie),
        new MigrateChangeValidationEnforceSchema(doobie),
        new CheckTableReportsExecutionTz(doobie),
        new DeleteArchiveTables(doobie),
        new MigrateTableCampaignEvents(doobie)
      )

      earlyDbChecks.checks()
      doobie
    }

    lazy val parseRules:                  ParseRules                  = new GitParseRules(
      ruleUnserialisation,
      gitConfigRepo,
      rulesDirectoryName
    )
    lazy val parseActiveTechniqueLibrary: ParseActiveTechniqueLibrary = new GitParseActiveTechniqueLibrary(
      activeTechniqueCategoryUnserialisation,
      activeTechniqueUnserialisation,
      directiveUnserialisation,
      gitConfigRepo,
      gitRevisionProvider,
      userLibraryDirectoryName
    )
    lazy val importTechniqueLibrary:      ImportTechniqueLibrary      = new ImportTechniqueLibraryImpl(
      rudderDitImpl,
      rwLdap,
      ldapEntityMapper,
      uptLibReadWriteMutex
    )
    lazy val parseGroupLibrary:           ParseGroupLibrary           = new GitParseGroupLibrary(
      nodeGroupCategoryUnserialisation,
      nodeGroupUnserialisation,
      gitConfigRepo,
      groupLibraryDirectoryName
    )
    lazy val parseGlobalParameter:        ParseGlobalParameters       = new GitParseGlobalParameters(
      globalParameterUnserialisation,
      gitConfigRepo,
      parametersDirectoryName
    )
    lazy val parseRuleCategories:         ParseRuleCategories         = new GitParseRuleCategories(
      ruleCategoryUnserialisation,
      gitConfigRepo,
      ruleCategoriesDirectoryName
    )
    lazy val importGroupLibrary:          ImportGroupLibrary          = new ImportGroupLibraryImpl(
      rudderDitImpl,
      rwLdap,
      ldapEntityMapper,
      groupLibReadWriteMutex
    )
    lazy val importRuleCategoryLibrary:   ImportRuleCategoryLibrary   = new ImportRuleCategoryLibraryImpl(
      rudderDitImpl,
      rwLdap,
      ldapEntityMapper,
      ruleCatReadWriteMutex
    )
    lazy val eventLogDeploymentServiceImpl = new EventLogDeploymentService(logRepository, eventLogDetailsServiceImpl)

    lazy val dependencyAndDeletionService: DependencyAndDeletionService = new DependencyAndDeletionServiceImpl(
      new FindDependenciesImpl(roLdap, rudderDitImpl, ldapEntityMapper),
      tenantCheckLogic,
      directiveRead.repository,
      directiveWrite.repository,
      ruleWrite.repository,
      groupWrite.repository
    )

    lazy val logDisplayerImpl:               LogDisplayer               =
      new LogDisplayer(reportsRepositoryImpl, configurationRepository, ruleRead.repository)
    lazy val categoryHierarchyDisplayerImpl: CategoryHierarchyDisplayer = new CategoryHierarchyDisplayer()
    lazy val dyngroupUpdaterBatch:           UpdateDynamicGroups        = new UpdateDynamicGroups(
      dynGroupServiceImpl,
      dynGroupUpdaterService,
      propertiesSyncService,
      asyncDeploymentAgentImpl,
      stringUuidGenerator,
      RUDDER_BATCH_DYNGROUP_UPDATEINTERVAL,
      () => configService.rudder_compute_dyngroups_max_parallelism().toBox
    )
    lazy val updateDynamicGroups = dyngroupUpdaterBatch

    lazy val dynGroupUpdaterService =
      new DynGroupUpdaterServiceImpl(groupRead.repository, groupWrite.repository, queryProcessor)

    lazy val dbCleaner: AutomaticReportsCleaning = {
      val cleanFrequency = AutomaticReportsCleaning.buildFrequency(
        RUDDER_BATCH_REPORTSCLEANER_FREQUENCY,
        RUDDER_BATCH_DATABASECLEANER_RUNTIME_MINUTE,
        RUDDER_BATCH_DATABASECLEANER_RUNTIME_HOUR,
        RUDDER_BATCH_DATABASECLEANER_RUNTIME_DAY
      ) match {
        case Full(freq) => freq
        case eb: EmptyBox =>
          val fail         = eb ?~! "automatic reports cleaner is not correct"
          val exceptionMsg =
            "configuration file (/opt/rudder/etc/rudder-webapp.conf) is not correctly set, cause is %s".format(fail.msg)
          throw new RuntimeException(exceptionMsg)
      }

      new AutomaticReportsCleaning(
        databaseManagerImpl,
        roLDAPConnectionProvider,
        RUDDER_BATCH_REPORTSCLEANER_DELETE_TTL,
        RUDDER_BATCH_REPORTSCLEANER_ARCHIVE_TTL,
        RUDDER_BATCH_REPORTSCLEANER_COMPLIANCE_DELETE_TTL,
        RUDDER_BATCH_REPORTSCLEANER_LOG_DELETE_TTL,
        cleanFrequency
      )
    }

    lazy val jdbcMaintenanceSchedule: JdbcMaintenanceSchedule = {
      JdbcMaintenanceSchedule.make(
        JdbcVacuum.all(doobie),
        hour = RUDDER_BATCH_DATABASECLEANER_RUNTIME_HOUR,
        minute = RUDDER_BATCH_DATABASECLEANER_RUNTIME_MINUTE
      )
    }

    lazy val techniqueLibraryUpdater = new CheckTechniqueLibrary(
      techniqueRepositoryImpl,
      techniqueStatusService,
      stringUuidGenerator,
      RUDDER_BATCH_TECHNIQUELIBRARY_UPDATEINTERVAL
    )

    lazy val jsTreeUtilServiceImpl = new JsTreeUtilService(directiveRead.repository, techniqueRepositoryImpl)

    /*
     * Cleaning actions are run in the case where the node was accepted, deleted, and unknown
     * (ie: we want to be able to run cleaning actions even on a node that was deleted in the past, but
     * for some reason the user discovers that there are remaining things, and they want to get rid of them
     * without knowing rudder internal place to look for all possible garbage)
     */

    /*
     * The list of post deletion action to execute in a shared reference, created at class instanciation.
     * External services can update it from removeNodeServiceImpl.
     */
    lazy val postNodeDeleteActions = Ref
      .make(
        //      new RemoveNodeInfoFromCache(ldapNodeInfoServiceImpl)
        new RemoveNodeFromGroups(groupRead.repository, groupWrite.repository)
        :: new CloseNodeConfiguration(updateExpectedRepo)
        :: new DeletePolicyServerPolicies(policyServerManagementService)
        :: new CleanUpCFKeys()
        :: new CleanUpNodePolicyFiles("/var/rudder/share")
        :: Nil
      )
      .runNow

    lazy val factRemoveNodeBackend = new FactRemoveNodeBackend(nodeFactRepository)

    lazy val removeNodeServiceImpl = new RemoveNodeServiceImpl(
      //    deprecated.ldapRemoveNodeBackend,
      factRemoveNodeBackend,
      nodeFactRepository,
      pathComputer,
      newNodeManagerImpl,
      tenantCheckLogic,
      postNodeDeleteActions,
      HOOKS_D,
      HOOKS_IGNORE_SUFFIXES,
      RUN_WITH_SUDO_HOOKS
    )

    lazy val healthcheckService = new HealthcheckService(
      List(
        CheckCoreNumber,
        CheckFreeSpace,
        new CheckFileDescriptorLimit(nodeFactRepository)
      )
    )

    lazy val healthcheckNotificationService = new HealthcheckNotificationService(healthcheckService, RUDDER_HEALTHCHECK_PERIOD)
    lazy val campaignSerializer             = {
      val s = new CampaignSerializer()
      // directive schedules are the one core-managed campaign type, other types come from plugins
      s.addJsonTranslater(com.normation.rudder.schedule.DirectiveScheduleSerializer)
      s
    }
    lazy val campaignEventRepo              = new CampaignEventRepositoryImpl(doobie, campaignSerializer, tenantCheckLogic, campaignRepo)
    lazy val campaignHooksRepository        = new FsCampaignHooksRepository(HOOKS_D)
    lazy val campaignHooksService           = new FsCampaignHooksService(HOOKS_D, HOOKS_IGNORE_SUFFIXES, RUN_WITH_SUDO_HOOKS)
    lazy val campaignArchiver               = new CampaignArchiverImpl(gitConfigRepo, "campaigns", personIdentService)

    lazy val campaignRepo = CampaignRepositoryImpl
      .make(campaignArchiver.campaignPath, campaignArchiver, campaignSerializer, campaignHooksRepository, tenantCheckLogic)
      .runOrDie(err => new RuntimeException(s"Error during initialization of campaign repository: " + err.fullMsg))

    lazy val directiveScheduleManagement = new com.normation.rudder.schedule.ScheduleManagementImpl(
      campaignRepo,
      com.normation.rudder.schedule.ScheduleEventBounds(
        RUDDER_DIRECTIVE_SCHEDULE_HORIZON_DAYS,
        RUDDER_DIRECTIVE_SCHEDULE_MIN_EVENTS,
        RUDDER_DIRECTIVE_SCHEDULE_MAX_EVENTS
      )
    )

    lazy val mainCampaignService = {
      val m = MainCampaignService
        .make(campaignEventRepo, campaignRepo, campaignHooksService, tenantCheckLogic, stringUuidGenerator, 1, 1)
        .runNow
      m.registerService(
        new com.normation.rudder.schedule.DirectiveScheduleCampaignHandler(
          directiveScheduleManagement,
          () => {
            IOResult.attempt(
              asyncDeploymentAgent ! AutomaticStartDeployment(
                com.normation.eventlog.ModificationId(stringUuidGenerator.newUuid),
                com.normation.rudder.domain.eventlog.RudderEventActor
              )
            )
          }
        )
      ).runNow
      m
    }
    lazy val jsonReportsAnalyzer = JSONReportsAnalyser(reportsRepository, propertyRepository)

    lazy val instanceUuidPath    = root / "var" / "rudder" / "lib" / "webapp" / "instance-id"
    lazy val instanceIdGenerator = new InstanceIdGeneratorImpl()
    lazy val instanceIdService   = InstanceIdService.make(instanceUuidPath, instanceIdGenerator).runNow

    /*
     * *************************************************
     * Bootstrap check actions
     * **************************************************
     */

    // These checks are done very early, before even looking for LDAP connection.
    // They should not use any dependencies that should not be part of the root of dependency tree
    // for initialization of services.
    lazy val earlyChecks = new OnceBootstrapChecks(
      "pre-LDAP/DB-connection checks",
      BootstrapLogger.Early,
      new CreateInstanceUuid(instanceUuidPath, instanceIdService)
    )

    // These checks are done at the end of service instantiation
    lazy val allBootstrapChecks = new SequentialImmediateBootStrapChecks(
      "post-service instantiation checks",
      BootstrapLogger,
      new CheckNcfTechniqueUpdate(
        techniqueWrite.storage,
        roLDAPApiAccountRepository.systemAPIAccount,
        stringUuidGenerator,
        updateTechniqueLibrary,
        ncfTechniqueReader,
        resourceFileService
      ),
      new MigrateProcessCommandNameQuery(rwLdap, rudderDit),
      new CheckTechniqueLibraryReload(
        techniqueRepositoryImpl,
        stringUuidGenerator
      ),
      new CheckEditorTechniqueStatus(techniqueCheckSyncService),
      new CheckDIT(pendingNodesDitImpl, acceptedNodesDitImpl, rudderDitImpl, rwLdap),
      new CheckUsersFile(rudderUserListProvider),
      new CheckInitUserTemplateLibrary(
        rudderDitImpl,
        rwLdap,
        techniqueRepositoryImpl,
        directiveRead.repository,
        directiveWrite.repository,
        stringUuidGenerator,
        asyncDeploymentAgentImpl
      ), // new CheckDirectiveBusinessRules()

      // must be after `CheckInitUserTemplateLibrary`: it aligns the library that check may have just created
      new CheckTechniqueLibraryTenants(techniqueLibraryTenantSync),
      new CheckRudderGlobalProperties(globalPropertyRead.repository, globalPropertyWrite.repository, stringUuidGenerator),
      new CheckInitXmlExport(itemArchiveManagerImpl, personIdentServiceImpl, stringUuidGenerator),
      new MigrateDirectiveWithSelectInputBroken(
        ncfTechniqueReader,
        directiveRead.repository,
        directiveWrite.repository,
        stringUuidGenerator
      ),
      new FixedPathLoggerMigration(),
      new DropNodeComplianceTables(doobie),
      new TriggerPolicyUpdate(
        asyncDeploymentAgent,
        stringUuidGenerator
      ),
      new RemoveFaultyLdapEntries(
        directiveWrite.repository,
        stringUuidGenerator
      ),
      new RemoveDefaultRootDescription(nodeFactRepository),
      new CreateSystemToken(
        systemTokenSecret,
        root / "var" / "rudder" / "run",
        RestAuthenticationFilter.API_TOKEN_HEADER
      ),
      new LoadNodeComplianceCache(
        nodeStatusReportRepository,
        nodeFactRepository,
        computeNodeStatusReportService,
        cachedNodeConfigurationService,
        doobie
      ),
      new CloseOpenUserSessions(userRepository)
    )

    //////////////////////////////////////////////////////////////////////////////////////////
    ////////////////////////////// Directive Editor and web fields //////////////////////////////
    //////////////////////////////////////////////////////////////////////////////////////////

    import com.normation.cfclerk.domain.*

    object FieldFactoryImpl extends DirectiveFieldFactory {
      // only one field

      override def forType(v: VariableSpec, id: String): DirectiveField = {
        val prefixSize = "size-"
        v match {
          case selectOne:       SelectOneVariableSpec        => new SelectOneField(id, selectOne.valueslabels)
          case select:          SelectVariableSpec           => new SelectField(id, select.valueslabels)
          case input:           InputVariableSpec            =>
            v.constraint.typeName match {
              case str: SizeVType =>
                new InputSizeField(
                  id,
                  () => configService.rudder_featureSwitch_directiveScriptEngine().toBox,
                  str.name.substring(prefixSize.size)
                )
              case SharedFileVType            => new FileField(id)
              case DestinationPathVType       => default(id)
              case DateVType(_)               => new DateField(Translator.isoDateFormatter)(id)
              case TimeVType(_)               => new TimeField(Translator.isoTimeFormatter)(id)
              case PermVType                  => new FilePermsField(id)
              case BooleanVType               => new CheckboxField(id)
              case TextareaVType(_)           =>
                new TextareaField(id, () => configService.rudder_featureSwitch_directiveScriptEngine().toBox)
              // Same field type for password and MasterPassword, difference is that master will have slave/used derived passwords, and password will not have any slave/used field
              case PasswordVType(algos)       =>
                new PasswordField(
                  id,
                  algos,
                  input.constraint.mayBeEmpty,
                  () => configService.rudder_featureSwitch_directiveScriptEngine().toBox
                )
              case MasterPasswordVType(algos) =>
                new PasswordField(
                  id,
                  algos,
                  input.constraint.mayBeEmpty,
                  () => configService.rudder_featureSwitch_directiveScriptEngine().toBox
                )
              case LinuxDerivedPasswordVType  => new DerivedPasswordField(id, HashAlgoConstraint.DerivedPasswordType.Linux)
              case _                          => default(id)
            }
          case predefinedField: PredefinedValuesVariableSpec => new ReadOnlyTextField(id)

          case _ =>
            logger.error(
              "Unexpected case : variable %s should not be displayed. Only select1, select or input can be displayed.".format(
                v.name
              )
            )
            default(id)
        }
      }

      override def default(id: String): DirectiveField =
        new TextField(id, () => configService.rudder_featureSwitch_directiveScriptEngine().toBox)
    }

    lazy val section2FieldService:       Section2FieldService   = {
      new Section2FieldService(FieldFactoryImpl, Translator.defaultTranslators)
    }
    lazy val directiveEditorServiceImpl: DirectiveEditorService =
      new DirectiveEditorServiceImpl(configurationRepository, section2FieldService)
    lazy val directiveEditorService = directiveEditorServiceImpl

    lazy val reportDisplayerImpl = new ReportDisplayer(
      ruleRead.repository,
      directiveRead.repository,
      nodeFactRepository,
      configService,
      logDisplayerImpl
    )
    lazy val propertyRepository  = new RudderPropertiesRepositoryImpl(doobie)
    lazy val autoReportLogger    = new AutomaticReportLogger(
      propertyRepository,
      reportsRepositoryImpl,
      ruleRead.repository,
      directiveRead.repository,
      nodeFactRepository,
      RUDDER_BATCH_REPORTS_LOGINTERVAL
    )

    ////////////////////// Snippet plugins & extension register //////////////////////
    lazy val snippetExtensionRegister: SnippetExtensionRegister = new SnippetExtensionRegisterImpl()
    snippetExtensionRegister.register(new RudderCompanyAccount())
    snippetExtensionRegister.register(new PolicyBackup())

    lazy val cachedNodeConfigurationService: CachedNodeConfigurationService = {
      BootProgress.step(BootPhase.Services, "load node configuration cache") {
        val cached = new CachedNodeConfigurationService(findExpectedRepo, nodeFactRepository)
        cached.init().runOrDie(err => new RuntimeException(s"Error when initializing node configuration cache: " + err))
        cached
      }
    }

    /*
     * Agent runs: we use a cache for them.
     */
    lazy val cachedAgentRunRepository = {
      val roRepo = new RoReportsExecutionRepositoryImpl(
        doobie,
        new WoReportsExecutionRepositoryImpl(doobie),
        cachedNodeConfigurationService,
        pgIn,
        RUDDER_JDBC_BATCH_MAX_SIZE
      )
      new CachedReportsExecutionRepository(
        roRepo
      )
    }
    lazy val roAgentRunsRepository: RoReportsExecutionRepository = cachedAgentRunRepository

    lazy val updatesEntryJdbcRepository = new LastProcessedReportRepositoryImpl(doobie)

    lazy val executionService = {
      new ReportsExecutionService(
        reportsRepository,
        updatesEntryJdbcRepository,
        recentChangesService,
        computeNodeStatusReportService,
        findNewNodeStatusReports
      )
    }

    lazy val aggregateReportScheduler = new FindNewReportsExecution(executionService, RUDDER_REPORTS_EXECUTION_INTERVAL)

    // aggregate information about node count
    // don't forget to start-it once out of the zone which lead to dead-lock (ie: in Lift boot)
    lazy val getNodeMetrics: FetchDataService =
      new FetchDataServiceImpl(nodeFactRepository, reportingService)

    lazy val historizeNodeCountBatch = for {
      gitLogger <- CommitLogServiceImpl.make(METRICS_NODES_DIRECTORY_GIT_ROOT)
      writer    <- WriteNodeCSV.make(METRICS_NODES_DIRECTORY_GIT_ROOT, ';', "yyyy-MM")
      service    = new HistorizeNodeCountService(
                     getNodeMetrics,
                     writer,
                     gitLogger,
                     DateTimeZone.UTC // never change log line
                   )
      cron      <- Scheduler.make(
                     METRICS_NODES_MIN_PERIOD,
                     METRICS_NODES_MAX_PERIOD,
                     s => service.scheduledLog(s),
                     "Automatic recording of active nodes".succeed
                   )
      _         <-
        ScheduledJobLoggerPure.metrics.info(
          s"Starting node count historization batch (min:${METRICS_NODES_MIN_PERIOD.render}; max:${METRICS_NODES_MAX_PERIOD.render})"
        )
      _         <- cron.start
    } yield ()

// provided as a callback on node fact repo
//    lazy val checkInventoryUpdate = new CheckInventoryUpdate(
//      nodeFactInfoService,
//      asyncDeploymentAgent,
//      stringUuidGenerator,
//      RUDDER_BATCH_CHECK_NODE_CACHE_INTERVAL
//    )

    lazy val asynComplianceService = new AsyncComplianceService(reportingService)

    /*
     * here goes deprecated services that we can't remove yet, for example because they are used for migration
     */
    object deprecated {
      lazy val ldapFullInventoryRepository = {
        new FullInventoryRepositoryImpl(
          inventoryDitService,
          inventoryMapper,
          rwLdap,
          INVENTORIES_THRESHOLD_PROCESSES_ISOLATED_WRITE
        )
      }

      lazy val softwareInventoryDAO: ReadOnlySoftwareDAO =
        new ReadOnlySoftwareDAOImpl(inventoryDitService, roLdap, inventoryMapper, LDAP_SOFTWARE_BY_NODE_BATCH_SIZE)

      lazy val softwareInventoryRWDAO: WriteOnlySoftwareDAO = new WriteOnlySoftwareDAOImpl(
        acceptedNodesDitImpl,
        rwLdap
      )

      lazy val softwareService: SoftwareService =
        new SoftwareServiceImpl(softwareInventoryDAO, softwareInventoryRWDAO, acceptedNodesDit)

      lazy val purgeUnreferencedSoftwares = {
        new PurgeUnreferencedSoftwares(
          softwareService,
          FiniteDuration(RUDDER_BATCH_DELETE_SOFTWARE_INTERVAL.toLong, "hours")
        )
      }

      lazy val ldapSoftwareSave = new NameAndVersionIdFinder("check_name_and_version", roLdap, inventoryMapper, acceptedNodesDit)

      lazy val internalAcceptedQueryProcessor =
        new InternalLDAPQueryProcessor(roLdap, acceptedNodesDitImpl, nodeDit, ditQueryDataImpl, ldapEntityMapper)

      lazy val internalPendingQueryProcessor = {
        val subGroup = new SubGroupComparatorRepository {
          override def getNodeIds(groupId: NodeGroupId)(implicit qc: QueryContext): IOResult[Chunk[NodeId]] = Chunk.empty.succeed

          override def getGroups(using qc: QueryContext): IOResult[Chunk[SubGroupChoice]] = Chunk.empty.succeed
        }
        new InternalLDAPQueryProcessor(
          roLdap,
          pendingNodesDitImpl,
          nodeDit,
          // here, we don't want to look for subgroups to show them in the form => always return an empty list
          new DitQueryData(
            pendingNodesDitImpl,
            nodeDit,
            rudderDit,
            new NodeQueryCriteriaData(() => subGroup, instanceIdService)
          ),
          ldapEntityMapper
        )
      }

      lazy val woLdapNodeRepository: WoNodeRepository = new WoLDAPNodeRepository(
        nodeDitImpl,
        acceptedNodesDit,
        ldapEntityMapper,
        rwLdap,
        logRepository,
        nodeReadWriteMutex,
        cachedNodeConfigurationService,
        computeNodeStatusReportService
      )
    }

    // reference services part of the API
    val rci = RudderServiceApi(
      roLdap,
      pendingNodesDitImpl,
      acceptedNodesDitImpl,
      nodeDitImpl,
      rudderDit,
      ruleRead.repository,
      ruleWrite.repository,
      groupRead.repository,
      groupWrite.repository,
      techniqueRepositoryImpl,
      techniqueArchiver,
      techniqueRepositoryImpl,
      directiveRead.repository,
      directiveWrite.repository,
      deprecated.softwareInventoryDAO,
      eventLogRepository,
      eventLogDetailsServiceImpl,
      reportingService,
      complianceAPIService,
      asynComplianceService,
      queryParser,
      inventoryHistoryJdbcRepository,
      inventoryLogEventServiceImpl,
      ruleApplicationStatusImpl,
      propertyEngineService,
      newNodeManagerImpl,
      nodeGridImpl,
      jsTreeUtilServiceImpl,
      directiveEditorService,
      userPropertyService,
      eventListDisplayerImpl,
      asyncDeploymentAgent,
      policyServerManagementService,
      dynGroupUpdaterService,
      dyngroupUpdaterBatch,
      deprecated.purgeUnreferencedSoftwares,
      databaseManagerImpl,
      dbCleaner,
      techniqueLibraryUpdater,
      autoReportLogger,
      removeNodeServiceImpl,
      reportDisplayerImpl,
      dependencyAndDeletionService,
      itemArchiveManagerImpl,
      personIdentServiceImpl,
      gitRevisionProviderImpl,
      logDisplayerImpl,
      queryProcessor,
      categoryHierarchyDisplayerImpl,
      dynGroupServiceImpl,
      ditQueryDataImpl,
      reportsRepository,
      eventLogDeploymentServiceImpl,
      new SrvGrid(roAgentRunsRepository, configService, scoreService),
      findExpectedRepo,
      roLDAPApiAccountRepository,
      woLDAPApiAccountRepository,
      cachedAgentRunRepository,
      pendingNodeCheckGroup,
      allBootstrapChecks,
      authenticationProviders,
      rudderUserListProvider,
      restCompletion,
      ApiInit.sharedFileApi,
      ApiInit.eventLogCoreService,
      ApiInit.eventLogApi,
      systemApiService11,
      staticResourceRewrite,
      stringUuidGenerator,
      inventoryWatcher,
      configService,
      historizeNodeCountBatch,
      policyGenerationBootGuard,
      healthcheckNotificationService,
      jsonPluginDefinition,
      pluginSettingsService,
      rudderApi,
      authorizationApiMapping,
      roleApiMapping,
      ruleCategoryRead.repository,
      ruleCategoryWrite.repository,
      workflowLevelService,
      ncfTechniqueReader,
      recentChangesService,
      ruleCategoryService,
      snippetExtensionRegister,
      clearCacheService,
      linkUtil,
      userRepository,
      userService,
      SupportedApiVersion.apiVersions,
      apiDispatcher,
      totpService,
      configurationRepository,
      roParameterService,
      agentRegister,
      asyncWorkflowInfo,
      commitAndDeployChangeRequest,
      doobie,
      workflowEventLogService,
      changeRequestEventLogService,
      changeRequestChangesUnserialisation,
      diffService,
      diffDisplayer,
      rwLdap,
      apiAuthorizationLevelService,
      tokenGenerator,
      globalPropertyRead.repository,
      globalPropertyWrite.repository,
      interpolationCompiler,
      policyGenerationHookService,
      campaignEventRepo,
      campaignRepo,
      mainCampaignService,
      directiveScheduleManagement,
      campaignSerializer,
      jsonReportsAnalyzer,
      aggregateReportScheduler,
      secretEventLogService,
      changeRequestChangesSerialisation,
      gitConfigRepo,
      gitModificationRepository,
      inventorySaver,
      inventoryDitService,
      nodeFactRepository,
      scoreServiceManager,
      scoreService,
      tenantCheckLogic,
      tenantService,
      computeNodeStatusReportService,
      scoreRepository,
      propertiesRepository,
      propertiesService,
      techniqueCheckSyncService,
      ruleValGeneratedHookService,
      instanceIdService,
      systemInfoService,
      techniqueWrite.repository,
      yamlTechniqueSerializer
    )

    // start init effects
    BootProgress.step(BootPhase.Services, "run deferred init effects") {
      ZIO.collectAllParDiscard(deferredEffects).runNow
    }

    // This needs to be done at the end, to be sure that all is initialized
    policyGenerationDynGroupUpdate.setDynamicsGroupsService(dyngroupUpdaterBatch)
    // we need to reference batches not part of the API to start them since
    // they are lazy val
    cleanOldInventoryBatch.start()
    gitFactRepoGC.start()
    gitConfigRepoGC.start()
    jdbcMaintenanceSchedule.start()
    rudderUserListProvider.registerCallback(UserRepositoryUpdateOnFileReload.createCallback(userRepository))
    userCleanupBatch.start()

    // init node properties - don't fail on error, just log
    BootProgress.step(BootPhase.Services, "resolve node properties") {
      propertiesService.updateAll().catchAll(err => ApplicationLoggerPure.warn(err.fullMsg)).runNow
    }

    // UpdateDynamicGroups is part of rci
    // reportingService part of rci
    // checkInventoryUpdate part of rci
    // purgeDeletedInventories part of rci
    // purgeUnreferencedSoftwares part of rci
    // AutomaticReportLogger part of rci
    // AutomaticReportsCleaning part of rci
    // CheckTechniqueLibrary part of rci
    // AutomaticReportsCleaning part of rci

    // return services part of the API
    rci
  }
}
