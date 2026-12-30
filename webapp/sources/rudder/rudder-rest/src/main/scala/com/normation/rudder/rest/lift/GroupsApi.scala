/*
 *************************************************************************************
 * Copyright 2017 Normation SAS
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

package com.normation.rudder.rest.lift

import com.normation.errors.*
import com.normation.rudder.api.ApiVersion
import com.normation.rudder.apidata.JsonQueryObjects.*
import com.normation.rudder.apidata.JsonResponseObjects.*
import com.normation.rudder.apidata.RenderInheritedProperties
import com.normation.rudder.apidata.ZioJsonExtractor
import com.normation.rudder.batch.AsyncDeploymentActor
import com.normation.rudder.batch.AutomaticStartDeployment
import com.normation.rudder.config.ReasonBehavior
import com.normation.rudder.config.UserPropertyService
import com.normation.rudder.domain.Constants
import com.normation.rudder.domain.nodes.*
import com.normation.rudder.domain.policies.GroupTarget
import com.normation.rudder.domain.policies.NonGroupRuleTarget
import com.normation.rudder.domain.policies.RuleTarget
import com.normation.rudder.domain.policies.SimpleTarget
import com.normation.rudder.domain.properties.FailedNodePropertyHierarchy
import com.normation.rudder.domain.properties.SuccessNodePropertyHierarchy
import com.normation.rudder.domain.properties.Visibility.Displayed
import com.normation.rudder.domain.reports.CompliancePrecision
import com.normation.rudder.facts.nodes.NodeFactRepository
import com.normation.rudder.facts.nodes.VisibleNodes
import com.normation.rudder.properties.NodePropertiesService
import com.normation.rudder.properties.PropertiesRepository
import com.normation.rudder.repository.CategoryAndNodeGroup
import com.normation.rudder.repository.FullNodeGroupCategory
import com.normation.rudder.repository.RoNodeGroupRepository
import com.normation.rudder.repository.WoNodeGroupRepository
import com.normation.rudder.rest.{GroupApi as API, *}
import com.normation.rudder.rest.RudderJsonRequest.*
import com.normation.rudder.rest.data.ComplianceApiData
import com.normation.rudder.rest.data.ComplianceFormat
import com.normation.rudder.rest.data.ComplianceUtils
import com.normation.rudder.rest.data.CsvCompliance.NodeGroupComplianceByNodeCsv
import com.normation.rudder.rest.data.CsvCompliance.NodeGroupComplianceByRuleCsv
import com.normation.rudder.rest.syntax.*
import com.normation.rudder.services.queries.CmdbQueryParser
import com.normation.rudder.services.queries.QueryProcessor
import com.normation.rudder.services.workflows.*
import com.normation.rudder.tenants.ChangeContext
import com.normation.rudder.tenants.QueryContext
import com.normation.rudder.tenants.TenantAccessGrant
import com.normation.utils.Csv.toCsv
import com.normation.utils.StringUuidGenerator
import io.scalaland.chimney.syntax.*
import net.liftweb.http.LiftResponse
import net.liftweb.http.PlainTextResponse
import net.liftweb.http.Req
import zio.Chunk
import zio.ZIO
import zio.syntax.*

class GroupsApi(
    propertiesService:   NodePropertiesService,
    zioJsonExtractor:    ZioJsonExtractor,
    uuidGen:             StringUuidGenerator,
    userPropertyService: UserPropertyService,
    service:             GroupApiService14,
    complianceService:   ComplianceAPIService
) extends LiftApiModuleProvider[API] {

  implicit def reasonBehavior: ReasonBehavior = userPropertyService.reasonsFieldBehavior

  def schemas: ApiModuleProvider[API] = API

  /*
   * The actual builder for the compliance API.
   * Depends of authz method and supported version.
   */
  def getLiftEndpoints(): List[LiftApiModule] = {
    API.endpoints.map {
      case API.ListGroups                             => List
      case API.GetGroupTree                           => GetTree
      case API.GroupDetails                           => Get
      case API.GroupInheritedProperties               => GroupInheritedProperties
      case API.GroupDisplayInheritedProperties        => GroupDisplayInheritedProperties
      case API.DeleteGroup                            => Delete
      case API.CreateGroup                            => Create
      case API.UpdateGroup                            => Update
      case API.DeleteGroupCategory                    => DeleteCategory
      case API.CreateGroupCategory                    => CreateCategory
      case API.GetGroupCategoryDetails                => GetCategory
      case API.UpdateGroupCategory                    => UpdateCategory
      case API.ReloadGroup                            => Reload
      case API.GetNodeGroupCompliance                 => GetNodeGroupCompliance
      case API.GetGlobalNodeGroupComplianceId         => GetGlobalNodeGroupComplianceId
      case API.GetTargetedNodeGroupComplianceId       => GetTargetedNodeGroupComplianceId
      case API.GetGlobalNodeGroupComplianceByRuleId   => GetGlobalNodeGroupComplianceByRuleId
      case API.GetTargetedNodeGroupComplianceByRuleId => GetTargetedNodeGroupComplianceByRuleId
      case API.GetGlobalNodeGroupComplianceByNodeId   => GetGlobalNodeGroupComplianceByNodeId
      case API.GetTargetedNodeGroupComplianceByNodeId => GetTargetedNodeGroupComplianceByNodeId
    }
  }

  // group categories
  //
  //
  //   API
  //
  //

  object List extends LiftApiModule0      {
    val schema:                                                                                                API.ListGroups.type = API.ListGroups
    def process0(version: ApiVersion, path: ApiPath, req: Req, params: DefaultParams, authzToken: AuthzToken): LiftResponse        = {
      implicit val qc: QueryContext = authzToken.qc
      val groups = service.listGroups()
      if (version.value <= 21) {
        groups.map(_.map(_.transformInto[JRGroupV21])).toLiftResponseList(params, schema)
      } else {
        groups.toLiftResponseList(params, schema)
      }
    }
  }
  object Get  extends LiftApiModuleString {
    val schema: API.GroupDetails.type = API.GroupDetails
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        sid:        String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      implicit val qc: QueryContext = authzToken.qc
      val group = for {
        id <- NodeGroupId.parse(sid).toIO
        g  <- service.groupDetails(id)
      } yield {
        g
      }

      if (version.value <= 21) {
        group.map(_.transformInto[JRGroupV21]).toLiftResponseOne(params, schema, s => Some(s.id))
      } else {
        group.toLiftResponseOne(params, schema, s => Some(s.id))
      }
    }
  }

  object GroupInheritedProperties extends LiftApiModuleString {
    val schema: API.GroupInheritedProperties.type = API.GroupInheritedProperties
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        sid:        String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      implicit val qc: QueryContext = authzToken.qc
      NodeGroupId
        .parse(sid)
        .toIO
        .flatMap(id => service.getNodePropertiesTree(id, RenderInheritedProperties.JSON))
        .toLiftResponseOne(params, schema, s => Some(s.groupId))
    }
  }

  object GroupDisplayInheritedProperties extends LiftApiModuleString {
    val schema: API.GroupDisplayInheritedProperties.type = API.GroupDisplayInheritedProperties
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        sid:        String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      implicit val qc: QueryContext = authzToken.qc
      NodeGroupId
        .parse(sid)
        .toIO
        .flatMap(id => service.getNodePropertiesTree(id, RenderInheritedProperties.HTML))
        .toLiftResponseOne(params, schema, s => Some(s.groupId))
    }
  }

  object Delete extends LiftApiModuleString {
    val schema: API.DeleteGroup.type = API.DeleteGroup
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        sid:        String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      implicit val qc: QueryContext = authzToken.qc
      val group = for {
        id <- NodeGroupId.parse(sid).toIO
        g  <- service.deleteGroup(id, params)
      } yield {
        g
      }

      if (version.value <= 21) {
        group.map(_.transformInto[JRGroupV21]).toLiftResponseOne(params, schema, s => Some(s.id))
      } else {
        group.toLiftResponseOne(params, schema, s => Some(s.id))
      }
    }
  }

  object Create extends LiftApiModule0 {
    val schema:                                                                                                API.CreateGroup.type = API.CreateGroup
    def process0(version: ApiVersion, path: ApiPath, req: Req, params: DefaultParams, authzToken: AuthzToken): LiftResponse         = {
      implicit val cc: ChangeContext = authzToken.qc.newCC(params.reason)
      val schemaGroup = for {
        restGroup <- zioJsonExtractor.extractGroup(req).chainError(s"Could not extract group parameters from request").toIO
        result    <- service.createGroup(
                       restGroup,
                       restGroup.id.getOrElse(NodeGroupId(NodeGroupUid(uuidGen.newUuid))),
                       restGroup.source
                     )
      } yield {
        val action = if (restGroup.source.nonEmpty) "cloneGroup" else schema.name
        (RudderJsonResponse.ResponseSchema(action, schema.dataContainer), result)
      }

      if (version.value <= 21) {
        schemaGroup
          .map((s, g) => (s, g.transformInto[JRGroupV21]))
          .toLiftResponseOneMap(
            params,
            schema,
            (schema, group) => (schema, group, Some(group.id))
          )
      } else {
        schemaGroup
          .toLiftResponseOneMap(
            params,
            schema,
            (schema, group) => (schema, group, Some(group.id))
          )
      }
    }
  }

  object Update extends LiftApiModuleString {
    val schema: API.UpdateGroup.type = API.UpdateGroup
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        sid:        String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      implicit val qc: QueryContext = authzToken.qc
      val group = for {
        restGroup <- zioJsonExtractor.extractGroup(req).chainError(s"Could not extract a group from request.").toIO
        id        <- NodeGroupId.parse(sid).toIO
        res       <- service.updateGroup(restGroup.copy(id = Some(id)), params)
        // await all properties update to guarantee that properties are resolved after group modification
        _         <- propertiesService.updateAll()
      } yield {
        res
      }

      if (version.value <= 21) {
        group.map(_.transformInto[JRGroupV21]).toLiftResponseOne(params, schema, s => Some(s.id))
      } else {
        group.toLiftResponseOne(params, schema, s => Some(s.id))
      }
    }
  }

  object Reload extends LiftApiModuleString {
    val schema: API.ReloadGroup.type = API.ReloadGroup
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        id:         String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      implicit val qc: QueryContext = authzToken.qc
      val group = service.reloadGroup(id, params)
      if (version.value <= 21) {
        group.map(_.transformInto[JRGroupV21]).toLiftResponseOne(params, schema, s => Some(s.id))
      } else {
        group.toLiftResponseOne(params, schema, s => Some(s.id))
      }
    }
  }

  // group categories
  object GetTree        extends LiftApiModule0      {
    val schema:                                                                                                API.GetGroupTree.type = API.GetGroupTree
    def process0(version: ApiVersion, path: ApiPath, req: Req, params: DefaultParams, authzToken: AuthzToken): LiftResponse          = {
      val tree = for {
        includeSystem <- zioJsonExtractor.extractIncludeSystem(req).toIO
        res           <-
          service
            .getCategoryTree(includeSystem.getOrElse(false))(using authzToken.qc)
            .map(JRGroupCategoriesFull(_))
            .chainError("Could not fetch Group tree")
      } yield {
        res
      }

      if (version.value <= 21) {
        tree
          .map(_.transformInto[JRGroupCategoriesFullV21])
          .toLiftResponseOne(params, schema, None)

      } else {
        tree.toLiftResponseOne(params, schema, None)
      }
    }
  }
  object GetCategory    extends LiftApiModuleString {
    val schema: API.GetGroupCategoryDetails.type = API.GetGroupCategoryDetails
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        id:         String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      service
        .getCategoryDetails(NodeGroupCategoryId(id))(using authzToken.qc)
        .map(JRGroupCategoriesMinimal(_))
        .chainError(s"Could not fetch Group category '${id}' details")
        .toLiftResponseOne(
          params,
          schema,
          _ => Some(id)
        )
    }
  }
  object DeleteCategory extends LiftApiModuleString {
    val schema: API.DeleteGroupCategory.type = API.DeleteGroupCategory
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        id:         String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      withChangeContext(req, authzToken) { implicit cc =>
        service
          .deleteCategory(NodeGroupCategoryId(id))
          .map(JRGroupCategoriesMinimal(_))
          .chainError(
            s"Could not delete Group category '${id}'"
          )
      }.toLiftResponseOne(
        params,
        schema,
        Some(id)
      )
    }
  }
  object UpdateCategory extends LiftApiModuleString {
    val schema: API.UpdateGroupCategory.type = API.UpdateGroupCategory
    def process(
        version:    ApiVersion,
        path:       ApiPath,
        id:         String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      withChangeContext(req, authzToken)(implicit cc => {
        (for {
          groupCategory        <- zioJsonExtractor.extractGroupCategory(req).toIO
          updatedGroupCategory <- service.updateCategory(NodeGroupCategoryId(id), groupCategory)
        } yield {
          JRGroupCategoriesMinimal(updatedGroupCategory)
        }).chainError(
          s"Could not update Group category '${id}'"
        )
      }).toLiftResponseOne(
        params,
        schema,
        Some(id)
      )
    }
  }
  object CreateCategory extends LiftApiModule0      {
    val schema:                                                                                                API.CreateGroupCategory.type = API.CreateGroupCategory
    def process0(version: ApiVersion, path: ApiPath, req: Req, params: DefaultParams, authzToken: AuthzToken): LiftResponse                 = {
      withChangeContext(req, authzToken)(implicit cc => {
        (for {
          groupCategory    <- zioJsonExtractor.extractGroupCategory(req).toIO
          newGroupCategory <- service.createCategory(NodeGroupCategoryId(uuidGen.newUuid), groupCategory)
        } yield {
          JRGroupCategoriesMinimal(newGroupCategory)
        }).chainError(
          s"Could not create group category"
        )
      }).toLiftResponseOne(
        params,
        schema,
        None
      )
    }
  }

  object GetNodeGroupCompliance extends LiftApiModule0 {
    override val schema: API.GetNodeGroupCompliance.type = API.GetNodeGroupCompliance

    override def process0(
        version:    ApiVersion,
        path:       ApiPath,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      given qc: QueryContext = authzToken.qc

      (for {
        precision   <- ComplianceUtils.extractPercentPrecision(req.params)
        targetFilter = TargetFilter.parse(req)

        group <- complianceService.getNodeGroupComplianceSummary(targetFilter, precision)
      } yield {
        given l: Int = 1 // it's a summary

        given p: CompliancePrecision = precision.getOrElse(CompliancePrecision.Level2)

        group.toList.map {
          case (id, (global, targeted)) =>
            ComplianceApiData.JsonByNodeGroupCompliance.ByNodeGroupSummaryApi(
              id,
              targeted.transformInto[ComplianceApiData.JsonByNodeGroupCompliance.ByNodeGroupComplianceApi],
              global.transformInto[ComplianceApiData.JsonByNodeGroupCompliance.ByNodeGroupComplianceApi]
            )
        }
      }).toLiftResponseGeneric(params, schema, IdTrace.Const(None)) { x =>
        given f: Boolean = params.prettify

        RudderJsonResponse.successList(RudderJsonResponse.toResponseSchema(schema), x)
      }
    }
  }

  object GetGlobalNodeGroupComplianceId extends LiftApiModule {
    override val schema: OneParam = API.GetGlobalNodeGroupComplianceId

    override def process(
        version:    ApiVersion,
        path:       ApiPath,
        groupId:    String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      given qc: QueryContext = authzToken.qc

      (for {
        level     <- ComplianceUtils.extractComplianceLevel(req.params)
        precision <- ComplianceUtils.extractPercentPrecision(req.params)
        target    <- ComplianceUtils
                       .parseSimpleTargetOrNodeGroupId(groupId)
                       .toIO
        group     <- complianceService.getNodeGroupCompliance(target, level)
      } yield {
        given l: Int = level.getOrElse(10)

        given p: CompliancePrecision = precision.getOrElse(CompliancePrecision.Level2)

        group.transformInto[ComplianceApiData.JsonByNodeGroupCompliance.ByNodeGroupComplianceApi]
      }).toLiftResponseGeneric(params, schema, IdTrace.Const(None)) { x =>
        given f: Boolean = params.prettify

        RudderJsonResponse.successOne(RudderJsonResponse.toResponseSchema(schema), x, None)
      }
    }
  }

  object GetTargetedNodeGroupComplianceId extends LiftApiModule {
    override val schema: OneParam = API.GetTargetedNodeGroupComplianceId

    override def process(
        version:    ApiVersion,
        path:       ApiPath,
        groupId:    String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      given qc: QueryContext = authzToken.qc

      (for {
        level     <- ComplianceUtils.extractComplianceLevel(req.params)
        precision <- ComplianceUtils.extractPercentPrecision(req.params)
        target    <- ComplianceUtils
                       .parseSimpleTargetOrNodeGroupId(groupId)
                       .toIO
        group     <- complianceService.getNodeGroupCompliance(target, level, isGlobalCompliance = false)
      } yield {
        given l: Int = level.getOrElse(10)

        given p: CompliancePrecision = precision.getOrElse(CompliancePrecision.Level2)

        group.transformInto[ComplianceApiData.JsonByNodeGroupCompliance.ByNodeGroupComplianceApi]
      }).toLiftResponseGeneric(params, schema, IdTrace.Const(None)) { x =>
        given f: Boolean = params.prettify

        RudderJsonResponse.successOne(RudderJsonResponse.toResponseSchema(schema), x, None)
      }
    }
  }

  private def getNodeGroupComplianceByRuleId(groupId: String, req: Req, params: DefaultParams, isGlobalCompliance: Boolean)(using
      qc:     QueryContext,
      schema: OneParam
  ): LiftResponse = {
    (for {
      level     <- ComplianceUtils.extractComplianceLevel(req.params)
      precision <- ComplianceUtils.extractPercentPrecision(req.params)
      format    <- ComplianceUtils.extractComplianceFormat(req.params)
      target    <- ComplianceUtils
                     .parseSimpleTargetOrNodeGroupId(groupId)
                     .toIO
      group     <- complianceService.getNodeGroupCompliance(target, level, isGlobalCompliance)
    } yield (level, precision, format, group)).toLiftResponseGeneric(params, schema, IdTrace.Const(None)) {
      (level, precision, format, group) =>
        format match {
          case ComplianceFormat.CSV  =>
            PlainTextResponse(group.rules.transformInto[Seq[NodeGroupComplianceByRuleCsv]].toCsv)
          case ComplianceFormat.JSON =>
            given l: Int                 = level.getOrElse(10)
            given p: CompliancePrecision = precision.getOrElse(CompliancePrecision.Level2)
            given f: Boolean             = params.prettify

            val complianceJson = group
              .transformInto[ComplianceApiData.JsonByNodeGroupCompliance.ByNodeGroupComplianceApi]
              .rules
              .getOrElse(Seq.empty)
              .toList
            RudderJsonResponse.successList(RudderJsonResponse.toResponseSchema(schema), complianceJson)
        }
    }
  }

  private def getNodeGroupComplianceByNodeId(groupId: String, req: Req, params: DefaultParams, isGlobalCompliance: Boolean)(using
      qc:     QueryContext,
      schema: OneParam
  ): LiftResponse = {
    (for {
      level     <- ComplianceUtils.extractComplianceLevel(req.params)
      precision <- ComplianceUtils.extractPercentPrecision(req.params)
      format    <- ComplianceUtils.extractComplianceFormat(req.params)
      target    <- ComplianceUtils
                     .parseSimpleTargetOrNodeGroupId(groupId)
                     .toIO
      group     <- complianceService.getNodeGroupCompliance(target, level, isGlobalCompliance)
    } yield (level, precision, format, group)).toLiftResponseGeneric(params, schema, IdTrace.Const(None)) {
      (level, precision, format, group) =>
        format match {
          case ComplianceFormat.CSV  =>
            PlainTextResponse(group.nodes.transformInto[Seq[NodeGroupComplianceByNodeCsv]].toCsv)
          case ComplianceFormat.JSON =>
            given l: Int                 = level.getOrElse(10)
            given p: CompliancePrecision = precision.getOrElse(CompliancePrecision.Level2)
            given f: Boolean             = params.prettify

            val complianceJson = group
              .transformInto[ComplianceApiData.JsonByNodeGroupCompliance.ByNodeGroupComplianceApi]
              .nodes
              .getOrElse(Seq.empty)
              .toList
            RudderJsonResponse.successList(RudderJsonResponse.toResponseSchema(schema), complianceJson)
        }
    }
  }

  object GetGlobalNodeGroupComplianceByRuleId extends LiftApiModule {
    override val schema: OneParam = API.GetGlobalNodeGroupComplianceByRuleId

    override def process(
        version:    ApiVersion,
        path:       ApiPath,
        groupId:    String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      given qc: QueryContext = authzToken.qc
      given OneParam = schema

      getNodeGroupComplianceByRuleId(groupId, req, params, isGlobalCompliance = true)
    }

  }

  object GetTargetedNodeGroupComplianceByRuleId extends LiftApiModule {
    override val schema: OneParam = API.GetTargetedNodeGroupComplianceByRuleId

    override def process(
        version:    ApiVersion,
        path:       ApiPath,
        groupId:    String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      given qc: QueryContext = authzToken.qc
      given OneParam = schema

      getNodeGroupComplianceByRuleId(groupId, req, params, isGlobalCompliance = false)
    }

  }

  object GetGlobalNodeGroupComplianceByNodeId extends LiftApiModule {
    override val schema: OneParam = API.GetGlobalNodeGroupComplianceByNodeId

    override def process(
        version:    ApiVersion,
        path:       ApiPath,
        groupId:    String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      given qc: QueryContext = authzToken.qc
      given OneParam = schema

      getNodeGroupComplianceByNodeId(groupId, req, params, isGlobalCompliance = true)
    }

  }

  object GetTargetedNodeGroupComplianceByNodeId extends LiftApiModule {
    override val schema: OneParam = API.GetTargetedNodeGroupComplianceByNodeId

    override def process(
        version:    ApiVersion,
        path:       ApiPath,
        groupId:    String,
        req:        Req,
        params:     DefaultParams,
        authzToken: AuthzToken
    ): LiftResponse = {
      given qc: QueryContext = authzToken.qc
      given OneParam = schema

      getNodeGroupComplianceByNodeId(groupId, req, params, isGlobalCompliance = false)
    }
  }

  // Extracts reason from the request and provide an (implicit ChangeContext)
  private def withChangeContext[A](req: Req, authzToken: AuthzToken)(
      block: ChangeContext => IOResult[A]
  ): IOResult[A] = {
    extractReason(req).toIO.flatMap { reason =>
      val cc = authzToken.qc.newCC(reason)
      block(cc)
    }
  }
}

/**
 * Query param filter for "groups" in group compliance summary endpoint.
 * The 'All' case can only know about non-special, so we can still have remaining special ones
 */
enum TargetFilter {
  case All(others: List[NonGroupRuleTarget])
  case Targets(targets: List[SimpleTarget])
}

object TargetFilter {
  def parse(req: Req): TargetFilter = {
    // values in "groups" are really targets, except for special values. We default to a group id otherwise
    val targets = req.params.getOrElse("groups", List.empty).flatMap(_.split(",").toList)
    if (targets.contains("all")) TargetFilter.All(targets.filterNot(_ == "all").flatMap(parseNonGroupRuleTarget))
    else TargetFilter.Targets(targets.flatMap(ComplianceUtils.parseSimpleTargetOrNodeGroupId(_).toOption))
  }

  extension (self: TargetFilter)
    def partitionTargets: (List[NonGroupRuleTarget], List[NodeGroupId]) = {
      self match {
        case TargetFilter.All(others)      => (others, List.empty)
        case TargetFilter.Targets(targets) =>
          targets.partitionMap {
            case GroupTarget(groupId) => Right(groupId)
            case t: NonGroupRuleTarget => Left(t)
          }
      }
    }
}

private def parseNonGroupRuleTarget(str: String): Option[NonGroupRuleTarget] = {
  // reject some subtypes as there is no parser for the subtype
  RuleTarget.unserOne(str).toOption.flatMap {
    case target: NonGroupRuleTarget => Some(target)
    case _:      GroupTarget        => None
  }
}

class GroupApiService14(
    nodeFactRepo:         NodeFactRepository,
    readGroup:            RoNodeGroupRepository,
    writeGroup:           WoNodeGroupRepository,
    propertiesRepo:       PropertiesRepository,
    propertiesService:    NodePropertiesService,
    uuidGen:              StringUuidGenerator,
    asyncDeploymentAgent: AsyncDeploymentActor,
    workflowLevelService: WorkflowLevelService,
    queryParser:          CmdbQueryParser,
    queryProcessor:       QueryProcessor
) {

  // used to filter the serialized group member ids (`nodeIds`), so a group visible to a tenant does not leak node ids
  // from tenants it can not see
  private def visibleNodes(implicit qc: QueryContext): IOResult[VisibleNodes] = nodeFactRepo.getVisibleNodes()

  private def createChangeRequest(
      diff:   ChangeRequestNodeGroupDiff,
      change: NodeGroupChangeRequest,
      params: DefaultParams
  )(implicit cc: ChangeContext) = {
    for {
      workflow <- workflowLevelService.getForNodeGroup(cc.actor, change)
      visible  <- visibleNodes(using cc.toQC)
      cr        = ChangeRequestService.createChangeRequestFromNodeGroup(
                    params.changeRequestName.getOrElse(s"${change.action.name} group '${change.newGroup.name}' from API"),
                    params.changeRequestDescription.getOrElse(""),
                    change.newGroup,
                    change.previousGroup,
                    diff,
                    cc.actor,
                    params.reason
                  )
      id       <- workflow.startWorkflow(cr)
    } yield {
      val optCrId = if (workflow.needExternalValidation()) Some(id) else None
      JRGroup.fromGroup(
        change.newGroup,
        change.category.getOrElse(readGroup.getRootCategory()(using cc.toQC).id),
        optCrId,
        visible
      )(using
        cc.toQC
      )
    }
  }

  def listGroups()(implicit qc: QueryContext): IOResult[Seq[JRGroup]] = {
    for {
      visible <- visibleNodes
      groups  <- readGroup.getGroupsByCategory(true).chainError("Could not fetch Groups")
    } yield {
      groups.values.flatMap { case CategoryAndNodeGroup(c, gs) => gs.map(JRGroup.fromGroup(_, c.id, None, visible)) }.toSeq
        .sortBy(_.id)
    }
  }

  def createGroup(
      restGroup:   JQGroup,
      nodeGroupId: NodeGroupId,
      clone:       Option[NodeGroupId]
  )(implicit cc: ChangeContext): ZIO[Any, RudderError, JRGroup] = {
    def actualGroupCreation(change: NodeGroupChangeRequest, groupId: NodeGroupId) = {
      (for {
        rootCat  <- readGroup.getRootCategoryPure()(using cc.toQC)
        cat       = change.category.getOrElse(rootCat.id)
        saveDiff <- writeGroup.create(change.newGroup, cat)
        // after group creation, its properties should be computed and resolved
        _        <- propertiesService.updateAll()
        visible  <- visibleNodes(using cc.toQC)
      } yield {
        if (saveDiff.needDeployment) {
          // Trigger a deployment only if it is needed
          asyncDeploymentAgent ! AutomaticStartDeployment(cc.modId, cc.actor)
        }
        JRGroup.fromGroup(saveDiff.group, cat, None, visible)(using cc.toQC)
      }).chainError(s"Could not create group '${change.newGroup.name}' (id:${groupId.serialize}).")
    }

    // decide if we should create a new group or clone an existing one
    // Return the source group to use in each case.
    def createOrClone(
        restGroup: JQGroup,
        groupId:   NodeGroupId,
        name:      String,
        clone:     Option[NodeGroupId]
    )(implicit cc: ChangeContext): IOResult[NodeGroupChangeRequest] = {
      implicit val qc: QueryContext = cc.toQC

      clone match {
        case Some(sourceId) =>
          // clone existing group
          for {
            pair    <- readGroup
                         .getNodeGroup(sourceId)
                         .chainError(
                           s"Could not create group '${name}' (id:${groupId.serialize}) by cloning group '${sourceId.serialize}')"
                         )
            id       = restGroup.id.getOrElse(NodeGroupId(NodeGroupUid(uuidGen.newUuid)))
            updated <- restGroup.updateGroup(pair._1, queryParser).toIO
          } yield {
            // in that case, we take rest category and if empty, we default to cloned group category
            val category = restGroup.categoryId.orElse(Some(pair._2))
            val withId   = updated.copy(id = id)
            NodeGroupChangeRequest(DGModAction.CreateSolo, withId, category, Some(pair._1))
          }

        case None =>
          // If enable is missing in parameter consider it to true
          val defaultEnabled = restGroup.enabled.getOrElse(true)
          // create from scratch - base rule is the same with default values
          val baseGroup      = {
            NodeGroup(
              groupId,
              name,
              "",
              Nil,
              None,
              isDynamic = true,
              serverList = Set(),
              _isEnabled = defaultEnabled,
              security = cc.accessGrant.restrictToWrite.toSecurityTag
            )
          }

          // if only the name parameter is set, consider it to be enabled
          // if not if workflow are enabled, consider it to be disabled
          // if there is no workflow, use the value used as parameter (default to true)
          // code extract :
          /*
           * if (restGroup.onlyName) true
           * else if (workflowEnabled) false
           * else defaultEnabled
           */
          for {
            updated  <- restGroup.updateGroup(baseGroup, queryParser).toIO
            change    = NodeGroupChangeRequest(DGModAction.CreateSolo, updated, restGroup.categoryId, Some(baseGroup))
            workflow <- workflowLevelService
                          .getForNodeGroup(cc.actor, change)
                          .chainError("Could not find workflow status for that rule creation")
          } yield {
            // we don't actually start a workflow, we only disable the group if a workflow should be
            // started. Update rule "enable" status accordingly.
            val enableCheck = restGroup.onlyName || (!workflow.needExternalValidation() && defaultEnabled)
            // Then enabled value in restRule will be used in the saved Rule
            change.copy(newGroup = change.newGroup.copy(_isEnabled = enableCheck))
          }
      }
    }

    (for {
      name    <- restGroup.displayName.checkMandatory(_.size > 3, _ => "'displayName' is mandatory and must be at least 3 char long")
      change  <- createOrClone(restGroup, nodeGroupId, name, clone)
      created <- actualGroupCreation(change, nodeGroupId)
    } yield {
      created
    }).chainError(s"Error when creating new group")
  }

  def groupDetails(id: NodeGroupId)(implicit qc: QueryContext): IOResult[JRGroup] = {
    for {
      visible <- visibleNodes
      gc      <- readGroup.getNodeGroup(id)
    } yield {
      JRGroup.fromGroup(gc._1, gc._2, None, visible)
    }
  }

  def reloadGroup(sid: String, params: DefaultParams)(implicit qc: QueryContext): IOResult[JRGroup] = {

    NodeGroupId.parse(sid).toIO.flatMap(readGroup.getNodeGroup).flatMap {
      case (group, cat) =>
        group.query match {
          case Some(query) =>
            queryProcessor
              .process(query)
              .toIO
              .flatMap { nodeIds =>
                val updatedGroup    = group.copy(serverList = nodeIds.toSet)
                val reloadGroupDiff = ModifyToNodeGroupDiff(updatedGroup)
                val change          = NodeGroupChangeRequest(DGModAction.Update, updatedGroup, Some(cat), Some(group))
                implicit val cc: ChangeContext = qc.newCC()
                createChangeRequest(reloadGroupDiff, change, params)
              }
              .chainError(s"Could not reload Group ${sid} details")

          case None =>
            visibleNodes(using qc).map(visible => JRGroup.fromGroup(group, cat, None, visible)(using qc))
        }
    }
  }

  def deleteGroup(id: NodeGroupId, params: DefaultParams)(implicit qc: QueryContext): IOResult[JRGroup] = {
    val error = Inconsistency(s"Could not delete group '${id.serialize}', cause is: system groups cannot be deleted.")
    readGroup
      .getNodeGroupOpt(id)
      // error should be thrown when group is system
      .reject {
        case Some((group, _)) if group.isSystem => error
      }
      .flatMap {
        case Some((group, cat)) =>
          val deleteGroupDiff = DeleteNodeGroupDiff(group)
          val change          = NodeGroupChangeRequest(DGModAction.Delete, group, Some(cat), Some(group))
          implicit val cc: ChangeContext = qc.newCC()
          createChangeRequest(deleteGroupDiff, change, params)

        case None =>
          JRGroup.empty(id.serialize).succeed
      }
  }

  def updateGroup(restGroup: JQGroup, params: DefaultParams)(implicit qc: QueryContext): IOResult[JRGroup] = {
    implicit val cc: ChangeContext = qc.newCC()
    for {
      id      <- restGroup.id.notOptional(s"You must specify the ID of the group that you want to update")
      pair    <- readGroup.getNodeGroup(id)
      updated <- restGroup.updateGroup(pair._1, queryParser).toIO
      diff     = ModifyToNodeGroupDiff(updated)
      optCat   = restGroup.categoryId.orElse(Some(pair._2))
      change   = NodeGroupChangeRequest(DGModAction.Update, updated, optCat, Some(pair._1))
      res     <- createChangeRequest(diff, change, params)
    } yield {
      res
    }
  }

  def getCategoryTree(includeSystem: Boolean)(implicit qc: QueryContext): IOResult[JRFullGroupCategory] = {
    def filterSystem(cat: FullNodeGroupCategory): FullNodeGroupCategory = {
      if (includeSystem) {
        cat
      } else {
        // system categories are only at root level
        cat.copy(
          subCategories = cat.subCategories.filterNot(_.isSystem),
          targetInfos = cat.targetInfos.filterNot(_.isSystem)
        )
      }
    }
    for {
      visible <- visibleNodes
      c       <- readGroup.getFullGroupLibrary()
    } yield {
      JRFullGroupCategory.fromCategory(filterSystem(c), None, visible)(using qc)
    }
  }

  def getCategoryDetails(id: NodeGroupCategoryId)(implicit qc: QueryContext): IOResult[JRMinimalGroupCategory] = {
    for {
      root     <- readGroup.getFullGroupLibrary()
      category <- root.allCategories.get(id).notOptional(s"Cannot find Group category '${id.value}'")
      parent   <- root.parentCategories.get(id).notOptional(s"Cannot find Group category '${id.value}' parent")
    } yield {
      JRMinimalGroupCategory.fromCategory(category, parent.id)
    }
  }

  def deleteCategory(
      id: NodeGroupCategoryId
  )(implicit cc: ChangeContext): IOResult[JRMinimalGroupCategory] = {
    for {
      root     <- readGroup.getFullGroupLibrary()(using cc.toQC)
      category <- root.allCategories.get(id).notOptional(s"Cannot find Group category '${id.value}'")
      _        <- ZIO.when(category.isSystem) {
                    Inconsistency(s"Could not delete group category '${id.value}', cause is: system categories cannot be deleted.").fail
                  }
      parent   <- root.parentCategories.get(id).notOptional(s"Cannot find Groupl category '${id.value}' parent")
      _        <- writeGroup.delete(id)
    } yield {
      JRMinimalGroupCategory.fromCategory(category, parent.id)
    }
  }

  def updateCategory(
      id:       NodeGroupCategoryId,
      restData: JQGroupCategory
  )(implicit cc: ChangeContext): IOResult[JRMinimalGroupCategory] = {
    for {
      root      <- readGroup.getFullGroupLibrary()(using cc.toQC)
      category  <- root.allCategories.get(id).notOptional(s"Cannot find Group category '${id.value}'")
      _         <- ZIO.when(category.isSystem) {
                     Inconsistency(s"Could not update group category '${id.value}', cause is: system categories cannot be updated.").fail
                   }
      oldParent <- root.parentCategories.get(id).notOptional(s"Cannot find Group category '${id.value}' parent")
      parent     = restData.parent.getOrElse(oldParent.id)
      update     = restData.update(category)
      _         <- writeGroup.saveGroupCategory(update.toNodeGroupCategory, parent)
    } yield {
      JRMinimalGroupCategory.fromCategory(update, parent)
    }
  }

  // defaultId: the id to use if restDateDidn't provide one
  def createCategory(
      defaultId: => NodeGroupCategoryId,
      restData:  JQGroupCategory
  )(implicit cc: ChangeContext): IOResult[JRMinimalGroupCategory] = {
    for {
      update  <- restData.create(defaultId).toIO
      category = update.toNodeGroupCategory
      parent   = restData.parent.getOrElse(Constants.ROOT_GROUP_CATEGORY)
      _       <- writeGroup.addGroupCategoryToCategory(category, parent)
    } yield {
      JRMinimalGroupCategory.fromCategory(update, parent)
    }
  }
  /*
   * the returned format is a list of properties:
   */
  def getNodePropertiesTree(
      groupId:      NodeGroupId,
      renderInHtml: RenderInheritedProperties
  )(implicit qc: QueryContext): IOResult[JRGroupInheritedProperties] = {
    for {
      groupLibrary <- readGroup.getFullGroupLibrary()
      allGroups     = groupLibrary.allGroups
      serverList    = allGroups.get(groupId).map(_.nodeGroup.serverList).getOrElse(Set.empty)

      nodes <- nodeFactRepo.getAll().map(_.filterKeys(serverList.contains(_)).values)

      // gather successfully resolved properties, for now nothing is done when there is an error for a failed one for a group (contrary to a node)
      parentProperties      <-
        propertiesRepo.getGroupProps(groupId).notOptional(s"Group with ID '${groupId.serialize}' was not found")
      checkedNodeProperties <-
        // to check for potential type conflicts in the properties of node, we need to look at each node
        ZIO.when(nodes.nonEmpty) {
          ZIO.foreach(nodes) { nodeFact =>
            // for each property, find merged properties for nodes in the group
            propertiesRepo
              .getNodeProps(nodeFact.id)
              .map(
                _.orEmpty // having no node properties means it's empty for that node
                  .prependFailureMessage(
                    s"Inherited properties are in an error state when searching properties in relation with group ${allGroups
                        .get(groupId)
                        .map(_.nodeGroup.name)
                        .getOrElse("current group")} (with ID '${groupId.serialize}') and all its nodes: "
                  )
              )
              .map(resolvedProperties => {
                // for each property of the group, search all properties in node properties
                // and take them into account for property status
                val childProperties = resolvedProperties.resolved
                val success         = parentProperties.resolved.collect {
                  case p if p.prop.visibility == Displayed =>
                    // a single node prop should be matching the current one
                    // and we should validate the found the hierarchy of the child node property found
                    val matchingChildProperties = childProperties.collectFirst {
                      case cp if cp.prop.name == p.prop.name => cp.hierarchy
                    }
                    InheritedPropertyStatus.fromChildren(
                      p,
                      matchingChildProperties
                    )
                }
                val error           = resolvedProperties match {
                  case f: FailedNodePropertyHierarchy  => PropertyStatus.fromFailedHierarchy(f)
                  case s: SuccessNodePropertyHierarchy => Chunk.empty
                }

                success ++ error
              })
          }
        }
      groupPropertyStatuses: Iterable[PropertyStatus] = checkedNodeProperties match {
                                                          case None            => // no Node is group : just use resolved group properties
                                                            parentProperties match {
                                                              case s: SuccessNodePropertyHierarchy =>
                                                                s.resolved.map(InheritedPropertyStatus.from(_))
                                                              case f: FailedNodePropertyHierarchy  =>
                                                                PropertyStatus.fromFailedHierarchy(f)
                                                            }
                                                          case Some(nodeProps) =>
                                                            nodeProps.flatten // gather all properties on every node
                                                        }
    } yield {
      JRGroupInheritedProperties.fromGroup(
        groupId,
        Chunk.from(groupPropertyStatuses),
        renderInHtml
      )
    }
  }
}
