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

import com.normation.errors.*
import com.normation.rudder.campaigns.CampaignId
import enumeratum.*
import java.time.Instant
import zio.json.enumeratum.*

/*
 * Kind of an occurrence of a directive schedule. Serialized (node compliance): names are stable.
 */
sealed abstract class ScheduleOccurrenceKind(override val entryName: String) extends EnumEntry

object ScheduleOccurrenceKind extends Enum[ScheduleOccurrenceKind] with EnumCodec[ScheduleOccurrenceKind] {
  // derived from the schedule recurrence
  case object Recurrent extends ScheduleOccurrenceKind("recurrent")
  // a "run now" request (DirectiveScheduleOneShot)
  case object OnDemand  extends ScheduleOccurrenceKind("on-demand")

  override def values: IndexedSeq[ScheduleOccurrenceKind] = findValues
}

/*
 * One occurrence of a directive schedule: the window during which the directive is allowed to run
 * once, and the id of the event sent to agents for it (the key of the agent "run once" lock).
 */
final case class ScheduleOccurrence(eventId: String, kind: ScheduleOccurrenceKind, window: ScheduleWindow)

/*
 * Occurrences of a directive schedule around a run time `t`, as the node configuration knows them:
 * - current: the occurrence containing `t`. An on-demand occurrence wins over a recurrent one;
 * - lastClosed: the most recent occurrence closed at `t`, of either kind. A recurrent one only
 *   counts if its event was generated (start before the horizon `d`);
 * - recurrentPastHorizon: the last recurrent window closed at `t` when its event was never
 *   generated, so the agent could not run in it.
 * See ADR 30420.
 */
final case class ScheduleOccurrences(
    current:              Option[ScheduleOccurrence],
    lastClosed:           Option[ScheduleOccurrence],
    recurrentPastHorizon: Option[ScheduleWindow]
)

object ScheduleOccurrences {

  /*
   * Return the recurrent windows around `t`, None when the schedule is disabled (no recurrent
   * occurrence exists then). Kept separate from `at` so that a caller can log a computation error
   * and still get the on-demand occurrences.
   */
  def recurrentWindows(schedule: JsonDirectiveSchedule, t: Instant): PureResult[Option[ScheduleWindows.Windows]] = {
    if (schedule.e) ScheduleWindows.findWindows(schedule.s, t, schedule.dl).map(Some(_))
    else Right(None)
  }

  private def recurrentOccurrence(scheduleId: CampaignId, w: ScheduleWindow): ScheduleOccurrence = {
    ScheduleOccurrence(DirectiveScheduleEvents.eventId(scheduleId, w), ScheduleOccurrenceKind.Recurrent, w)
  }

  private def onDemandOccurrences(schedule: JsonDirectiveSchedule): List[ScheduleOccurrence] = {
    schedule.os.map(o => ScheduleOccurrence(o.eventId, ScheduleOccurrenceKind.OnDemand, ScheduleWindow(o.start, o.end)))
  }

  /*
   * Return the occurrences of `schedule` around `t`, given its recurrent windows around `t`
   * (see `recurrentWindows`). A current recurrent window counts whether or not its event was
   * generated (rule 5 of ADR 28181 compliance).
   */
  def at(
      scheduleId: CampaignId,
      schedule:   JsonDirectiveSchedule,
      recurrent:  Option[ScheduleWindows.Windows],
      t:          Instant
  ): ScheduleOccurrences = {
    def hasEvent(w: ScheduleWindow): Boolean = schedule.d.exists(maxDate => !w.start.isAfter(maxDate))

    val onDemand = onDemandOccurrences(schedule)

    val current = {
      onDemand
        .filter(_.window.contains(t))
        .maxByOption(_.window.start)
        .orElse(recurrent.flatMap(_.current).map(recurrentOccurrence(scheduleId, _)))
    }

    val recurrentClosed = recurrent.flatMap(_.lastClosed)
    val lastClosed      = {
      val r = recurrentClosed.filter(hasEvent).map(recurrentOccurrence(scheduleId, _))
      (r.toList ::: onDemand.filter(_.window.isClosedAt(t))).maxByOption(_.window.start)
    }

    ScheduleOccurrences(current, lastClosed, recurrentClosed.filterNot(hasEvent))
  }

  /*
   * Return the first occurrence of `schedule` starting after `t`, of either kind; recurrent ones only
   * when the schedule is enabled. An on-demand occurrence wins over a recurrent one starting at the
   * same instant.
   */
  def next(scheduleId: CampaignId, schedule: JsonDirectiveSchedule, t: Instant): PureResult[Option[ScheduleOccurrence]] = {
    val recurrent = {
      // the first window is the one containing `t` when there is one: the next one is then the second
      if (schedule.e) DirectiveScheduleEvents.occurrencesFrom(schedule.s, t, 2, schedule.dl).map(_.find(_.start.isAfter(t)))
      else Right(None)
    }
    recurrent.map { r =>
      (onDemandOccurrences(schedule).filter(_.window.start.isAfter(t)) ::: r.map(recurrentOccurrence(scheduleId, _)).toList)
        .minByOption(_.window.start)
    }
  }
}
