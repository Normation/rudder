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

package com.normation.rudder.repository.jdbc

import com.normation.BoxSpecMatcher
import com.normation.eventlog.EventActor
import com.normation.eventlog.EventLogDetails
import com.normation.eventlog.ModificationId
import com.normation.rudder.domain.eventlog.CreateAPIAccountEventLog
import com.normation.rudder.domain.eventlog.DeleteAPIAccountEventLog
import com.normation.rudder.domain.eventlog.ModifyAPIAccountEventLog
import java.time.Instant
import org.junit.runner.RunWith
import org.specs2.mutable.Specification
import org.specs2.runner.JUnitRunner

@RunWith(classOf[JUnitRunner])
class TestHideApiTokenHashes extends Specification with BoxSpecMatcher {

  val createEventLog = CreateAPIAccountEventLog(
    EventLogDetails(
      id = Some(10),
      modificationId = Some(ModificationId("mod-id")),
      principal = EventActor("actor1"),
      creationDate = Instant.parse("2026-06-06T15:59:35.297+02:00"),
      cause = None,
      severity = 30,
      reason = None,
      details = <details/>
    )
  )
  val deleteEventLog = DeleteAPIAccountEventLog(
    EventLogDetails(
      id = Some(11),
      modificationId = None,
      principal = EventActor("actor2"),
      creationDate = Instant.parse("2026-06-06T15:59:35.297+02:00"),
      cause = Some(1),
      severity = 60,
      reason = Some("this api account is no longer used"),
      details = <details/>
    )
  )
  val modifyEventLog = ModifyAPIAccountEventLog(
    EventLogDetails(
      id = None,
      modificationId = None,
      principal = EventActor("actor3"),
      creationDate = Instant.parse("2026-06-06T15:59:35.297+02:00"),
      cause = None,
      reason = None,
      details = <details/>
    )
  )

  "hideApiTokenHash" should {

    "hide api token hashes in CreateApiAccount event logs that contain an api token hash" in {
      val detailsWithToken = <entry>
        <apiAccount fileFormat="6" changeType="add">
          <id>c331c718-db0e-429e-b800-20b055ca6a67</id>
          <name>Test account with some acl scala 3</name>
          <token>
            v2:449967a9c3a1cf25b6333fa531626e1a9375accf889dea3063b8707debde9f033535082a31de85c34c71d8be9b228f38e6cde467d6f3ba423d99437899bfb1d6
          </token>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-06-06T13:59:59.613+02:00</creationDate>
          <tokenGenerationDate>2026-06-06T13:59:59.613+02:00</tokenGenerationDate>
          <tenants>*</tenants>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2025-06-06T15:59:35.297+02:00</expirationDate>
          <lastAuthentication>2025-05-07T00:11:22.345+02:00</lastAuthentication>
        </apiAccount>
      </entry>

      val detailsNoToken = <entry>
        <apiAccount fileFormat="6" changeType="add">
          <id>c331c718-db0e-429e-b800-20b055ca6a67</id>
          <name>Test account with some acl scala 3</name>
          <token>[REDACTED V2 ApiTokenHash]</token>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-06-06T13:59:59.613+02:00</creationDate>
          <tokenGenerationDate>2026-06-06T13:59:59.613+02:00</tokenGenerationDate>
          <tenants>*</tenants>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2025-06-06T15:59:35.297+02:00</expirationDate>
          <lastAuthentication>2025-05-07T00:11:22.345+02:00</lastAuthentication>
        </apiAccount>
      </entry>

      val actual   = EventLogJdbcRepository.hideApiTokenHash(
        createEventLog.copy(eventDetails = createEventLog.eventDetails.copy(details = detailsWithToken))
      )
      val expected = createEventLog.copy(eventDetails = createEventLog.eventDetails.copy(details = detailsNoToken))
      actual must beEqualTo(expected)
    }

    "hide api token hashes in DeleteApiAccount event logs that contain an api token hash" in {
      val detailsWithToken = <entry>
        <apiAccount fileFormat="6" changeType="delete">
          <id>5bdc42d1-f435-497b-a68a-3f8da411ad56</id>
          <name>api1</name>
          <token>
            34c24515872e3e9819030fa8c8df0ea95dc1ac6819d861c5dc59cf78fd9817b72b6f7bec49edb5fe0cc3837684df6778cb80fd7b1ee1e4f12b83eff54067674b
          </token>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-12-03T14:33:12.128Z</creationDate>
          <tokenGenerationDate>2026-12-03T14:34:04.564Z</tokenGenerationDate>
          <tenants>*</tenants>
          <lastAuthentication>never</lastAuthentication>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2027-01-03T14:33:06.922Z</expirationDate>
        </apiAccount>
      </entry>

      val detailsNoToken = <entry>
        <apiAccount fileFormat="6" changeType="delete">
          <id>5bdc42d1-f435-497b-a68a-3f8da411ad56</id>
          <name>api1</name>
          <token>[REDACTED V1 ApiTokenHash]</token>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-12-03T14:33:12.128Z</creationDate>
          <tokenGenerationDate>2026-12-03T14:34:04.564Z</tokenGenerationDate>
          <tenants>*</tenants>
          <lastAuthentication>never</lastAuthentication>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2027-01-03T14:33:06.922Z</expirationDate>
        </apiAccount>
      </entry>

      val actual   = EventLogJdbcRepository.hideApiTokenHash(
        deleteEventLog.copy(eventDetails = deleteEventLog.eventDetails.copy(details = detailsWithToken))
      )
      val expected = deleteEventLog.copy(eventDetails = deleteEventLog.eventDetails.copy(details = detailsNoToken))
      actual must beEqualTo(expected)
    }

    "hide api token hashes in ModifyApiAccount event logs that contain api token hashes in both the from and to nodes (token was regenerated)" in {
      val detailsWithToken = <entry>
        <apiAccount fileFormat="6" changeType="modify">
          <id>account-id</id>
          <token>
            <from>
              v2:378395b8e256e2efa66348102495d5384d9e0aa6c2cc85a6485c8e37239edf4c8b2b612a8028e5cd8cb39cafc81d36ce0b1f3de102528cf7f9501d6d2281a36c
            </from>
            <to>
              v2:7a0cfc043f84ddf5fb717cbeada36082732efdb270b980cd90dcc60a82501a470d5eb6a7d60730f812e451f03f93fbf4ac06311790ce57763a3cd8303a1e83ef
            </to>
          </token>
          <tokenGenerationDate>
            <from>2026-12-04T16:49:22.827Z</from>
            <to>2026-12-04T16:49:26.762Z</to>
          </tokenGenerationDate>
        </apiAccount>
      </entry>

      val detailsNoToken = <entry>
        <apiAccount fileFormat="6" changeType="modify">
          <id>account-id</id>
          <token>
            <from>[REDACTED V2 ApiTokenHash]</from>
            <to>[REDACTED V2 ApiTokenHash]</to>
          </token>
          <tokenGenerationDate>
            <from>2026-12-04T16:49:22.827Z</from>
            <to>2026-12-04T16:49:26.762Z</to>
          </tokenGenerationDate>
        </apiAccount>
      </entry>

      val actual   = EventLogJdbcRepository.hideApiTokenHash(
        modifyEventLog.copy(eventDetails = modifyEventLog.eventDetails.copy(details = detailsWithToken))
      )
      val expected = modifyEventLog.copy(eventDetails = modifyEventLog.eventDetails.copy(details = detailsNoToken))
      actual must beEqualTo(expected)
    }

    "hide api token hashes in ModifyApiAccount event logs that contain an api token hash in the to node only (token was created)" in {
      val detailsWithToken = <entry>
        <apiAccount fileFormat="6" changeType="modify">
          <id>account-id</id>
          <token>
            <from/>
            <to>
              
              v2:378395b8e256e2efa66348102495d5384d9e0aa6c2cc85a6485c8e37239edf4c8b2b612a8028e5cd8cb39cafc81d36ce0b1f3de102528cf7f9501d6d2281a36c</to>
          </token>
          <tokenGenerationDate>
            <from>2026-12-04T16:49:14.724Z</from>
            <to>2026-12-04T16:49:22.827Z</to>
          </tokenGenerationDate>
        </apiAccount>
      </entry>

      val detailsNoToken = <entry>
        <apiAccount fileFormat="6" changeType="modify">
          <id>account-id</id>
          <token>
            <from/>
            <to>[REDACTED V2 ApiTokenHash]</to>
          </token>
          <tokenGenerationDate>
            <from>2026-12-04T16:49:14.724Z</from>
            <to>2026-12-04T16:49:22.827Z</to>
          </tokenGenerationDate>
        </apiAccount>
      </entry>

      val actual   = EventLogJdbcRepository.hideApiTokenHash(
        modifyEventLog.copy(eventDetails = modifyEventLog.eventDetails.copy(details = detailsWithToken))
      )
      val expected = modifyEventLog.copy(eventDetails = modifyEventLog.eventDetails.copy(details = detailsNoToken))
      actual must beEqualTo(expected)
    }

    "not modify CreateApiAccount event logs that do not contain an api token hash" in {
      val detailsNoToken = <entry>
        <apiAccount fileFormat="6" changeType="add">
          <id>a</id>
          <name>a</name>
          <token/>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-12-04T14:49:46.526Z</creationDate>
          <tokenGenerationDate>2026-12-04T14:49:46.526Z</tokenGenerationDate>
          <tenants>*</tenants>
          <lastAuthentication>never</lastAuthentication>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2027-01-04T14:49:39.296Z</expirationDate>
        </apiAccount>
      </entry>

      val eventLog = createEventLog.copy(eventDetails = createEventLog.eventDetails.copy(details = detailsNoToken))

      val actual   = EventLogJdbcRepository.hideApiTokenHash(eventLog)
      val expected = eventLog
      actual must beEqualTo(expected)
    }

    "not modify DeleteApiAccount event logs that do not contain an api token hash" in {
      val detailsNoToken = <entry>
        <apiAccount fileFormat="6" changeType="delete">
          <id>a</id>
          <name>a</name>
          <token/>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-12-04T14:49:46.526Z</creationDate>
          <tokenGenerationDate>2026-12-04T14:49:46.526Z</tokenGenerationDate>
          <tenants>*</tenants>
          <lastAuthentication>never</lastAuthentication>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2027-01-04T14:49:39.296Z</expirationDate>
        </apiAccount>
      </entry>

      val eventLog = deleteEventLog.copy(eventDetails = deleteEventLog.eventDetails.copy(details = detailsNoToken))

      val actual   = EventLogJdbcRepository.hideApiTokenHash(eventLog)
      val expected = eventLog
      actual must beEqualTo(expected)
    }

    "not modify ModifyApiAccount event logs that do not contain an api token hash" in {
      val detailsNoToken = <entry>
        <apiAccount fileFormat="6" changeType="modify">
          <id>9b6f1083-5087-4a0f-949e-90c768e47d75</id>
          <name>
            <from>abc</from>
            <to>abcdef</to>
          </name>
          <description>
            <from/>
            <to>new description</to>
          </description>
          <accountKind>
            <from>rw</from>
            <to>ro</to>
          </accountKind>
        </apiAccount>
      </entry>

      val eventLog = modifyEventLog.copy(eventDetails = modifyEventLog.eventDetails.copy(details = detailsNoToken))

      val actual   = EventLogJdbcRepository.hideApiTokenHash(eventLog)
      val expected = eventLog
      actual must beEqualTo(expected)
    }

    "not modify CreateApiAccount event logs in which api token hashes are already redacted" in {
      val detailsRedactedToken = <entry>
        <apiAccount fileFormat="6" changeType="add">
          <id>a</id>
          <name>a</name>
          <token>[REDACTED V1 ApiTokenHash]</token>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-12-04T14:49:46.526Z</creationDate>
          <tokenGenerationDate>2026-12-04T14:49:46.526Z</tokenGenerationDate>
          <tenants>*</tenants>
          <lastAuthentication>never</lastAuthentication>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2027-01-04T14:49:39.296Z</expirationDate>
        </apiAccount>
      </entry>

      val eventLog = createEventLog.copy(eventDetails = createEventLog.eventDetails.copy(details = detailsRedactedToken))

      val actual   = EventLogJdbcRepository.hideApiTokenHash(eventLog)
      val expected = eventLog
      actual must beEqualTo(expected)
    }

    "not modify DeleteApiAccount event logs in which api token hashes are already redacted" in {
      val detailsRedactedToken = <entry>
        <apiAccount fileFormat="6" changeType="delete">
          <id>a</id>
          <name>a</name>
          <token>[REDACTED V2 ApiTokenHash]</token>
          <description/>
          <isEnabled>true</isEnabled>
          <creationDate>2026-12-04T14:49:46.526Z</creationDate>
          <tokenGenerationDate>2026-12-04T14:49:46.526Z</tokenGenerationDate>
          <tenants>*</tenants>
          <lastAuthentication>never</lastAuthentication>
          <kind>public</kind>
          <authorization>rw</authorization>
          <expirationDate>2027-01-04T14:49:39.296Z</expirationDate>
        </apiAccount>
      </entry>

      val eventLog = deleteEventLog.copy(eventDetails = deleteEventLog.eventDetails.copy(details = detailsRedactedToken))

      val actual   = EventLogJdbcRepository.hideApiTokenHash(eventLog)
      val expected = eventLog
      actual must beEqualTo(expected)
    }

    "not modify ModifyApiAccount event logs in which api token hashes are already redacted (token created)" in {
      val detailsRedactedToken = <entry>
        <apiAccount fileFormat="6" changeType="modify">
          <id>account-id</id>
          <token>
            <from/>
            <to>[REDACTED V2 ApiTokenHash]</to>
          </token>
          <tokenGenerationDate>
            <from>2026-12-04T16:49:14.724Z</from>
            <to>2026-12-04T16:49:22.827Z</to>
          </tokenGenerationDate>
        </apiAccount>
      </entry>

      val eventLog = modifyEventLog.copy(eventDetails = modifyEventLog.eventDetails.copy(details = detailsRedactedToken))

      val actual   = EventLogJdbcRepository.hideApiTokenHash(eventLog)
      val expected = eventLog
      actual must beEqualTo(expected)
    }

    "not modify ModifyApiAccount event logs in which api token hashes are already redacted (token regenerated)" in {
      val detailsRedactedToken = <entry>
        <apiAccount fileFormat="6" changeType="modify">
          <id>account-id</id>
          <token>
            <from>[REDACTED V1 ApiTokenHash]</from>
            <to>[REDACTED V1 ApiTokenHash]</to>
          </token>
          <tokenGenerationDate>
            <from>2026-12-04T16:49:14.724Z</from>
            <to>2026-12-04T16:49:22.827Z</to>
          </tokenGenerationDate>
        </apiAccount>
      </entry>

      val eventLog = modifyEventLog.copy(eventDetails = modifyEventLog.eventDetails.copy(details = detailsRedactedToken))

      val actual   = EventLogJdbcRepository.hideApiTokenHash(eventLog)
      val expected = eventLog
      actual must beEqualTo(expected)
    }

  }

}
