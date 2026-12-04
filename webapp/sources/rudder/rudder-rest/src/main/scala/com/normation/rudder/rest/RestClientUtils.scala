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
package com.normation.rudder.rest

import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.X509ExtendedTrustManager

object RestClientUtils {

  /**
   * Encode a body of params into valid body for Content-Type: application/x-www-form-urlencoded
   */
  def formUrlEncodedBody(params: List[(String, String)]): String = {
    def encode(s: String): String = URLEncoder.encode(s, StandardCharsets.UTF_8)
    params.map { case (name, value) => s"${encode(name)}=${encode(value)}" }.mkString("&")
  }

  /**
   * A "trust everything" SSL context, to be used only for connections where certificate
   * verification is intentionally disabled (the internal connection toward the relay, and
   * datasources configured without SSL check). It's just an `X509ExtendedTrustManager`
   * that does nothing. Never use it globally, it should be a configuration option in HTTP clients that use it.
   */
  val dangerousIgnoreCertValidation: SSLContext = {
    val checkNothing = new X509ExtendedTrustManager {
      override def checkClientTrusted(chain: Array[X509Certificate], authType: String): Unit = ()
      override def checkServerTrusted(chain: Array[X509Certificate], authType: String): Unit = ()
      override def checkClientTrusted(chain: Array[X509Certificate], authType: String, socket: java.net.Socket): Unit = ()
      override def checkServerTrusted(chain: Array[X509Certificate], authType: String, socket: java.net.Socket): Unit = ()
      override def checkClientTrusted(chain: Array[X509Certificate], authType: String, engine: SSLEngine):       Unit = ()
      override def checkServerTrusted(chain: Array[X509Certificate], authType: String, engine: SSLEngine):       Unit = ()
      override def getAcceptedIssuers(): Array[X509Certificate] = Array.empty
    }
    val context      = SSLContext.getInstance("TLS")
    context.init(null, Array(checkNothing), null)
    context
  }

}
