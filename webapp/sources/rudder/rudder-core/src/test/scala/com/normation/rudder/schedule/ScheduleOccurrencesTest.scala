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
import java.time.Instant
import java.time.OffsetDateTime
import java.time.ZoneOffset
import org.junit.runner.RunWith
import org.specs2.mutable.*
import org.specs2.runner.JUnitRunner

/*
 * Occurrences of a directive schedule around a time t, recurrent and on-demand ones together
 * (ADR 30420). Schedule: daily 4:00-6:00 UTC.
 */
@RunWith(classOf[JUnitRunner])
class ScheduleOccurrencesTest extends Specification {

  val id: CampaignId = CampaignId("sched1")

  def date(day: Int, hour: Int, minute: Int = 0): Instant = {
    OffsetDateTime.of(2026, 6, day, hour, minute, 0, 0, ZoneOffset.UTC).toInstant
  }

  def schedule(enabled: Boolean, maxDate: Option[Instant], os: List[DirectiveScheduleOneShot]): JsonDirectiveSchedule = {
    JsonDirectiveSchedule(id, enabled, maxDate, Daily(Time(4, 0), Time(6, 0), Some(ScheduleTimeZone("UTC"))), os, None)
  }

  def recurrent(day: Int): ScheduleOccurrence = {
    val w = ScheduleWindow(date(day, 4), date(day, 6))
    ScheduleOccurrence(DirectiveScheduleEvents.eventId(id, w), ScheduleOccurrenceKind.Recurrent, w)
  }

  def onDemand(o: DirectiveScheduleOneShot): ScheduleOccurrence = {
    ScheduleOccurrence(o.eventId, ScheduleOccurrenceKind.OnDemand, ScheduleWindow(o.start, o.end))
  }

  def at(s: JsonDirectiveSchedule, t: Instant): ScheduleOccurrences = {
    ScheduleOccurrences.at(id, s, ScheduleOccurrences.recurrentWindows(s, t).toOption.flatten, t)
  }

  val overlapping: DirectiveScheduleOneShot = DirectiveScheduleOneShot("od-overlap", date(10, 4, 30), date(10, 5, 30))
  val evening:     DirectiveScheduleOneShot = DirectiveScheduleOneShot("od-evening", date(10, 18), date(10, 18, 30))

  "occurrences at t" should {
    "give the on-demand occurrence as current when it overlaps the recurrent one" in {
      at(schedule(enabled = true, Some(date(30, 0)), List(overlapping)), date(10, 5)).current === Some(onDemand(overlapping))
    }
    "give the recurrent occurrence as current otherwise" in {
      at(schedule(enabled = true, Some(date(30, 0)), Nil), date(10, 5)).current === Some(recurrent(10))
    }
    "give no recurrent occurrence when the schedule is disabled, but the on-demand ones" in {
      val o = at(schedule(enabled = false, Some(date(30, 0)), List(evening)), date(10, 19))
      (o.current === None) and (o.lastClosed === Some(onDemand(evening)))
    }
    "give the most recent closed occurrence of either kind" in {
      at(schedule(enabled = true, Some(date(30, 0)), List(evening)), date(10, 19)).lastClosed === Some(onDemand(evening)) and
      at(schedule(enabled = true, Some(date(30, 0)), List(evening)), date(11, 7)).lastClosed === Some(recurrent(11))
    }
    "not give a closed recurrent occurrence whose event was not generated" in {
      val o = at(schedule(enabled = true, Some(date(9, 6)), Nil), date(10, 7))
      (o.lastClosed === None) and (o.recurrentPastHorizon === Some(ScheduleWindow(date(10, 4), date(10, 6))))
    }
  }

  "next occurrence after t" should {
    "be the next recurrent one when t is in a recurrent window" in {
      ScheduleOccurrences.next(id, schedule(enabled = true, None, Nil), date(10, 5)) must beRight(Some(recurrent(11)))
    }
    "be the next recurrent one when t is between windows" in {
      ScheduleOccurrences.next(id, schedule(enabled = true, None, Nil), date(10, 7)) must beRight(Some(recurrent(11)))
    }
    "be an on-demand one when it starts first" in {
      ScheduleOccurrences.next(id, schedule(enabled = true, None, List(evening)), date(10, 7)) must beRight(
        Some(onDemand(evening))
      )
    }
    "only be an on-demand one when the schedule is disabled" in {
      (ScheduleOccurrences.next(id, schedule(enabled = false, None, List(evening)), date(10, 7)) must beRight(
        Some(onDemand(evening))
      )) and
      (ScheduleOccurrences.next(id, schedule(enabled = false, None, List(evening)), date(10, 19)) must beRight(None))
    }
  }
}
