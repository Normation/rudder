/*
 *************************************************************************************
 * Copyright 2011 Normation SAS
 *************************************************************************************
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 * http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 *************************************************************************************
 */

package com.normation.ldap.listener

import com.normation.ldap.ldif.*
import com.normation.ldap.sdk.*
import com.normation.ldap.sdk.syntax.UnboundidLDAPConnection
import com.normation.zio.*
import com.unboundid.ldap.listener.InMemoryDirectoryServer
import com.unboundid.ldap.listener.InMemoryDirectoryServerConfig
import com.unboundid.ldap.sdk.schema.Schema
import com.unboundid.ldif.LDIFReader
import java.net.URL
import scala.util.Using
import zio.*

/**
 * A class that provides a connection provider which use an
 * UnboundID in memory directory server.
 * The directory instance is created and started with the class instantiation.
 * LDIF are read from URLs, so they load the same from a directory or from inside a jar.
 */
class InMemoryDsConnectionProvider[CON <: RoLDAPConnection](
    config:             InMemoryDirectoryServerConfig,
    // LDIF entries loaded at start, for example bootstrap data
    bootstrapLDIFs:     Seq[URL],
    val ldifFileLogger: LDIFFileLogger
) extends LDAPConnectionProvider[CON] with OneConnectionProvider[CON] with UnboundidConnectionProvider {

  /**
   * The actual In Memory server on which the connection
   * will lead.
   * It is exposed (public) to allow access to intersting
   * methods, like all the "assertEntry..." methods
   */
  val server = new InMemoryDirectoryServer(config)
  bootstrapLDIFs.foreach(url => Using.resource(new LDIFReader(url.openStream()))(server.importFromLDIF(false, _)))
  server.startListening

  override def toConnectionString: String           = "in-memory-ldap-connection"
  override def semaphore:          Semaphore        = ZioRuntime.unsafeRun(Semaphore.make(1))
  override val connection:         Ref[Option[CON]] = ZioRuntime.unsafeRun(Ref.make(Option.empty[CON]))

  override def newUnboundidConnection: UnboundidLDAPConnection = server.getConnection

  def newConnection: ZIO[Any, LDAPRudderError, CON] = {
    LDAPIOResult.attempt(new RwLDAPConnection(newUnboundidConnection, ldifFileLogger).asInstanceOf[CON])
  }
}

object InMemoryDsConnectionProvider {

  def apply[CON <: RoLDAPConnection](
      baseDNs:        Seq[String],
      schemaLDIFs:    Seq[URL],
      bootstrapLDIFs: Seq[URL],
      ldifFileLogger: LDIFFileLogger
  ): InMemoryDsConnectionProvider[CON] = {
    // the configuration takes one schema: the schema files are merged, a later definition overrides an earlier one
    val schema = Schema.mergeSchemas(schemaLDIFs.map(readSchema)*)
    val config = new InMemoryDirectoryServerConfig(baseDNs*)
    config.setSchema(schema)
    new InMemoryDsConnectionProvider[CON](config, bootstrapLDIFs, ldifFileLogger)
  }

  /**
   * The URL of a resource seen by `loader`. Pass the loader of a class from the module or test-jar that holds
   * the resource: it sees the resource whatever the classloader layering of the test runner.
   * Throws when the resource is missing.
   */
  def classpathResource(loader: ClassLoader)(name: String): URL = {
    Option(loader.getResource(name)).getOrElse(
      throw new IllegalArgumentException(s"Missing classpath resource '${name}'")
    )
  }

  /**
   * Number of entries in the LDIF, to check what the server loaded.
   */
  def countEntries(ldifs: Seq[URL]): Int = {
    ldifs.map { url =>
      Using.resource(new LDIFReader(url.openStream()))(reader =>
        Iterator.continually(reader.readEntry()).takeWhile(_ != null).size
      )
    }.sum
  }

  // Schema.getSchema returns null when the LDIF has no entry
  private def readSchema(url: URL): Schema = {
    Option(Using.resource(url.openStream())(Schema.getSchema(_))).getOrElse(
      throw new IllegalArgumentException(s"No schema entry in LDIF '${url.toString}'")
    )
  }
}
