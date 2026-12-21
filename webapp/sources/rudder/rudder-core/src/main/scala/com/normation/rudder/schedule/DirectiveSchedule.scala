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

package com.normation.rudder.schedule

import com.normation.rudder.campaigns.*
import com.normation.rudder.campaigns.CampaignSerializer.*
import com.normation.rudder.tenants.SecurityTag
import com.softwaremill.quicklens.*
import io.scalaland.chimney.*
import java.time.Instant
import zio.json.JsonCodec
import zio.json.jsonDiscriminator
import zio.json.jsonExplicitEmptyCollections
import zio.json.jsonHint

/*
 * A directive schedule is a very particular schedule type which
 * control the fact that a directive is enabled or disabled during a given run on the
 * agent side. But on the rudder compliance side, the fact that the directive is
 * disabled keeps the previous compliance (if any).
 */

object DirectiveScheduleType extends CampaignType("directive-schedule")

/*
 * A one time, on-demand occurrence window (see "run now" feature). Contrary to the
 * recurrent occurrences derived from the campaign schedule, its event id is random
 * and stored: it must remain stable across policy generations for the agent
 * "run once by event" lock, and can't be derived from a recurrence rule.
 */
case class DirectiveScheduleOneShot(
    eventId: String,
    start:   Instant,
    end:     Instant
) derives JsonCodec

// maxDate : date up to which events are generated (may be none before first policy generation for that schedule).
//           Must be consistent for all nodes.
// oneShots: on-demand occurrence windows, generated even when the campaign is disabled
//           (a disabled directive schedule means "never runs, except on demand").
//           Expired ones are pruned when the campaign is next saved.
case class DirectiveScheduleDetails(
    scheduleType: String, // for documentation: benchmarks, system-update, etc
    maxDate:      Option[Instant],
    oneShots:     List[DirectiveScheduleOneShot]
) extends CampaignDetails
    derives JsonCodec

object DirectiveScheduleDetails {
  def empty = DirectiveScheduleDetails("generic", None, Nil)
}

// The only goal of this trait is to be able to provide a discriminator in json,
// zio-json allow to have discriminator only on sealed trait
@jsonDiscriminator("campaignType")
sealed trait DirectiveScheduleFamily extends Campaign derives JsonCodec {
  override def version:      Int          = 1
  override def campaignType: CampaignType = DirectiveScheduleType
}

@jsonHint(DirectiveScheduleType.value)
case class DirectiveSchedule(info: CampaignInfo, details: DirectiveScheduleDetails = DirectiveScheduleDetails.empty)
    extends DirectiveScheduleFamily derives JsonCodec {
  override def copyWithId(newId: CampaignId): Campaign = this.modify(_.info.id).setTo(newId)
  override def setScheduleTimeZone(newScheduleTimeZone: ScheduleTimeZone): Campaign =
    this.modify(_.info.schedule).using(_.atTimeZone(newScheduleTimeZone))
  override def withSecurity(security: Option[SecurityTag]): Campaign = this.modify(_.info.security).setTo(security)
}

object DirectiveSchedule {

  // transform into json short representation of directive schedules
  implicit val transformDirectiveSchedule: Transformer[DirectiveSchedule, JsonDirectiveSchedule] = {
    Transformer
      .define[DirectiveSchedule, JsonDirectiveSchedule]
      .withFieldComputed(_.id, _.info.id)
      .withFieldComputed(_.e, _.info.status.value == CampaignStatusValue.Enabled)
      .withFieldComputed(_.s, _.info.schedule)
      .withFieldComputed(_.d, _.details.maxDate)
      .withFieldComputed(_.os, _.details.oneShots)
      .withFieldComputed(_.delay, _.info.delay)
      .buildTransformer
  }
}

/*
 * We need a short version of directive schedule to be kept in node configuration / expected reports.
 * The on-demand one shot windows are part of it: they must be in the node configuration hash (so
 * that a "run now" rewrites node policies) and in expected reports (so that compliance knows an
 * on-demand window exists, even when the schedule is disabled).
 */
@jsonExplicitEmptyCollections(encoding = false, decoding = false)
case class JsonDirectiveSchedule(
    id:    CampaignId,
    e:     Boolean,                        // enabled == true <=> status == enabled, else false
    d:     Option[Instant],                // max date up to which events were generated for that schedule
    s:     CampaignSchedule,               // that's a complicated data format, keep it like that
    os:    List[DirectiveScheduleOneShot], // on-demand one shot windows ("run now")
    delay: Option[DelayUnit] = None        // delay applied to every recurrent window, as on the campaign
) derives JsonCodec

/*
 * A schedule event that will be saved in rudder.json for the module
 */
case class DirectiveScheduleEvent(
    id:        CampaignId,
    eventId:   String,
    eventType: String, // for documentation, "benchmarks", etc
    name:      String, // schedule name + event information
    notBefore: Instant,
    notAfter:  Instant
) derives JsonCodec
