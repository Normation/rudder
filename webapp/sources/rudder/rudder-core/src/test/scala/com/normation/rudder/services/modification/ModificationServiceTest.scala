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

package com.normation.rudder.services.modification

import com.normation.errors.*
import com.normation.eventlog.*
import com.normation.rudder.db.DB
import com.normation.rudder.domain.eventlog.ClearCacheEventLog
import com.normation.rudder.git.GitArchiveId
import com.normation.rudder.git.GitCommitId
import com.normation.rudder.repository.*
import com.normation.rudder.tenants.*
import com.normation.zio.*
import java.time.Instant
import org.eclipse.jgit.lib.PersonIdent
import org.junit.runner.*
import org.specs2.mutable.*
import org.specs2.runner.*
import zio.Chunk
import zio.syntax.*

/*
 * An event log rollback restores whole libraries, so the archive manager refuses it to an actor with a tenant
 * restriction (ADR 30394-group-members-and-tenants). The service must hand it the change context of the user asking for
 * the rollback, not a system one.
 */
@RunWith(classOf[JUnitRunner])
class ModificationServiceTest extends Specification {

  private val checkTenant: TenantCheckLogic =
    new DefaultTenantCheckLogic(InMemoryTenantService.make(List(TenantId("zoneA"))).runNow)

  private val restored = GitCommitId("restored")

  // the guard of ItemArchiveManagerImpl.rollback, the other operations are not used
  private object archiveManager extends ItemArchiveManager {
    override def rollback(
        archiveId:        GitCommitId,
        commiter:         PersonIdent,
        rollbackedEvents: Seq[EventLog],
        target:           EventLog,
        rollbackPosition: RollbackPosition
    )(implicit cc: ChangeContext): IOResult[GitCommitId] = checkTenant.checkAdmin.as(restored)

    override def exportAll(commiter: PersonIdent, modId: ModificationId, actor: EventActor, reason: Option[String])(implicit
        qc: QueryContext
    ): IOResult[(GitArchiveId, NotArchivedElements)] = ???
    override def exportRules(
        commiter: PersonIdent,
        modId:    ModificationId,
        actor:    EventActor,
        reason:   Option[String]
    ): IOResult[GitArchiveId] = ???
    override def exportTechniqueLibrary(
        commiter: PersonIdent,
        modId:    ModificationId,
        actor:    EventActor,
        reason:   Option[String]
    ): IOResult[(GitArchiveId, NotArchivedElements)] = ???
    override def exportGroupLibrary(commiter: PersonIdent, modId: ModificationId, actor: EventActor, reason: Option[String])(
        implicit qc: QueryContext
    ): IOResult[GitArchiveId] = ???
    override def exportParameters(
        commiter: PersonIdent,
        modId:    ModificationId,
        actor:    EventActor,
        reason:   Option[String]
    ): IOResult[GitArchiveId] = ???
    override def importAll(archiveId: GitCommitId, commiter: PersonIdent)(implicit cc: ChangeContext): IOResult[GitCommitId] = ???
    override def importRules(archiveId: GitCommitId, commiter: PersonIdent)(implicit cc: ChangeContext): IOResult[GitCommitId] =
      ???
    override def importTechniqueLibrary(archiveId: GitCommitId, commiter: PersonIdent)(implicit
        cc: ChangeContext
    ): IOResult[GitCommitId] = ???
    override def importGroupLibrary(archiveId: GitCommitId, commiter: PersonIdent)(implicit
        cc: ChangeContext
    ): IOResult[GitCommitId] = ???
    override def importParameters(archiveId: GitCommitId, commiter: PersonIdent)(implicit
        cc: ChangeContext
    ): IOResult[GitCommitId] = ???
    override def importHeadAll(commiter: PersonIdent)(implicit cc: ChangeContext): IOResult[GitCommitId] = ???
    override def importHeadRules(commiter:            PersonIdent)(implicit cc: ChangeContext): IOResult[GitCommitId] = ???
    override def importHeadTechniqueLibrary(commiter: PersonIdent)(implicit cc: ChangeContext): IOResult[GitCommitId] = ???
    override def importHeadGroupLibrary(commiter:     PersonIdent)(implicit cc: ChangeContext): IOResult[GitCommitId] = ???
    override def importHeadParameters(commiter:       PersonIdent)(implicit cc: ChangeContext): IOResult[GitCommitId] = ???
    override def getFullArchiveTags:      IOResult[Map[Instant, GitArchiveId]] = ???
    override def getGroupLibraryTags:     IOResult[Map[Instant, GitArchiveId]] = ???
    override def getTechniqueLibraryTags: IOResult[Map[Instant, GitArchiveId]] = ???
    override def getRulesTags:            IOResult[Map[Instant, GitArchiveId]] = ???
    override def getParametersTags:       IOResult[Map[Instant, GitArchiveId]] = ???
  }

  private object gitModifications extends GitModificationRepository {
    override def getCommits(modificationId: ModificationId): IOResult[Option[GitCommitId]] = Some(GitCommitId("c")).succeed
    override def addCommit(commit:          GitCommitId, modId: ModificationId): IOResult[DB.GitCommitJoin] = ???
  }

  private val service = new ModificationService(gitModifications, archiveManager)

  private val event: EventLog = ClearCacheEventLog(
    EventLogDetails(
      modificationId = Some(ModificationId("m")),
      principal = EventActor("admin"),
      reason = None,
      details = EventLog.emptyDetails,
      securityTag = None
    )
  )
  private val committer = new PersonIdent("user", "user@example.com")

  private val tenantUser: ChangeContext =
    QueryContext(EventActor("zoneA user"), TenantAccessGrant.ByTenants(Chunk(TenantAccess(TenantId("zoneA"))))).newCC(None)
  private val admin:      ChangeContext = QueryContext(EventActor("admin user"), TenantAccessGrant.All).newCC(None)

  "A rollback to or before an event log" should {
    "be refused to a user with a tenant restriction" in {
      (service.restoreToEventLog(event, committer, Seq(event), event)(using tenantUser).either.runNow must beLeft) and
      (service.restoreBeforeEventLog(event, committer, Seq(event), event)(using tenantUser).either.runNow must beLeft)
    }
    "be done for an administrator" in {
      (service.restoreToEventLog(event, committer, Seq(event), event)(using admin).either.runNow must beRight(restored)) and
      (service.restoreBeforeEventLog(event, committer, Seq(event), event)(using admin).either.runNow must beRight(restored))
    }
  }
}
