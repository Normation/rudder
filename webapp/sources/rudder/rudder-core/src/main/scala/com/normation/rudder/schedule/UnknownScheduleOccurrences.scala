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

import com.normation.inventory.domain.NodeId
import com.normation.rudder.campaigns.CampaignId
import com.normation.rudder.domain.policies.DirectiveId
import com.normation.rudder.domain.reports.NodeExpectedReports
import com.normation.rudder.domain.reports.NodeStatusReport
import com.normation.utils.DateFormaterService.toJavaInstant
import zio.*

/*
 * Stored compliance of directives scheduled now, holding results without the occurrence they refer to,
 * for one schedule: compliance stored before ADR 30420, or results of agents that ignore schedules.
 * Each node gets its occurrence back with its next run in a window of the schedule.
 */
final case class UnknownScheduleOccurrences(scheduleId: CampaignId, directives: Set[DirectiveId], nodes: Set[NodeId])

object UnknownScheduleOccurrences {

  /*
   * Return the schedules with unknown occurrences, sorted by schedule id. A directive is scheduled
   * when the current expected reports of the node give it a schedule; nodes without expected
   * reports are skipped.
   */
  def find(
      reports:  Map[NodeId, NodeStatusReport],
      expected: Map[NodeId, Option[NodeExpectedReports]]
  ): List[UnknownScheduleOccurrences] = {
    val unknown = for {
      (nodeId, report) <- reports.toList
      nodeExpected     <- expected.get(nodeId).flatten.toList
      schedules         = (for {
                            r <- nodeExpected.ruleExpectedReports
                            d <- r.directives
                            s <- d.scheduleId
                          } yield (r.ruleId, d.directiveId) -> s).toMap
      rule             <- report.reports.getReports().toList
      directive        <- rule.directives.values.toList
      scheduleId       <- schedules.get((rule.ruleId, directive.directiveId)).toList
      if directive.occurrence.isEmpty && directive.lastUpdate(rule.agentRunTime.map(_.toJavaInstant)).isDefined
    } yield (scheduleId, directive.directiveId, nodeId)

    unknown
      .groupBy(_._1)
      .map { case (scheduleId, l) => UnknownScheduleOccurrences(scheduleId, l.map(_._2).toSet, l.map(_._3).toSet) }
      .toList
      .sortBy(_.scheduleId.value)
  }

  /*
   * Log one info line by schedule with unknown occurrences, nothing when there is none.
   */
  def log(unknown: List[UnknownScheduleOccurrences]): UIO[Unit] = {
    ZIO.foreachDiscard(unknown) { u =>
      DirectiveScheduleLogger.info(
        s"Directive schedule '${u.scheduleId.value}': the run window of the last results of ${u.nodes.size} node(s) " +
        s"for directive(s) ${u.directives.map(_.serialize).toList.sorted.mkString("'", "', '", "'")} is unknown. These " +
        s"results were collected before Rudder recorded run windows in compliance, or by agents that ignore " +
        s"schedules (older than 9.2). Each node gets its run window back with its next run in a window of the schedule."
      )
    }
  }
}
