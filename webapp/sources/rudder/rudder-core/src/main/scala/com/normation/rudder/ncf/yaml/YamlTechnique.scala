/*
 *************************************************************************************
 * Copyright 2023 Normation SAS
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

package com.normation.rudder.ncf.yaml

import com.normation.cfclerk.domain.LoadTechniqueError.Consistancy
import com.normation.cfclerk.domain.ReportingLogic
import com.normation.cfclerk.domain.ReportingLogic.WeightedReport
import com.normation.errors.*
import com.normation.inventory.domain.Version
import com.normation.rudder.domain.policies.PolicyMode
import com.normation.rudder.ncf.*
import com.normation.rudder.tenants.SecurityTag
import com.normation.utils.StringUuidGenerator
import zio.json.*
import zio.json.ast.Json
import zio.json.yaml.*
import zio.syntax.*

/*
 * Here we provide the datatype used to communicate with rudderc
 * Any changes here will have some impact on rudderc usage
 * and vice versa, any change in rudderc format should also be done here
 */

case class Technique(
    id:            BundleName,
    name:          String,
    version:       Version,
    description:   Option[String],
    documentation: Option[String],
    tags:          Option[Map[String, Json]],
    category:      Option[String],
    params:        Option[List[TechniqueParameter]],
    items:         List[MethodItem],
    policy_types:  Option[List[String]],
    security:      Option[SecurityTag]
)

case class MethodItem(
    // Common fields
    id:                   Option[String],
    name:                 Option[String],
    reporting:            Option[Reporting],
    condition:            Option[String],
    tags:                 Option[Map[String, Json]],
    // Call specific fields
    method:               Option[String],
    params:               Option[Map[ParameterId, String]],
    // Block specific fields
    items:                Option[List[MethodItem]],
    policy_mode_override: Option[PolicyMode],
    foreach:              Option[List[Map[String, String]]],
    foreach_name:         Option[String]
)

case class Reporting(
    mode: String,
    id:   Option[String]
)

case class TechniqueParameter(
    id:            ParameterId,
    name:          String,
    description:   Option[String],
    documentation: Option[String],
    constraints:   Constraints
)

object YamlTechniqueSerializer {
  final private case class YamlTechniqueParsingError(msg: String) extends RudderError

  implicit val encoderParameterId:        JsonEncoder[ParameterId]        = JsonEncoder[String].contramap(_.value)
  implicit val encoderFieldParameterId:   JsonFieldEncoder[ParameterId]   = JsonFieldEncoder[String].contramap(_.value)
  implicit val encoderBundleName:         JsonEncoder[BundleName]         = JsonEncoder[String].contramap(_.value)
  implicit val encoderVersion:            JsonEncoder[Version]            = JsonEncoder[String].contramap(_.value)
  implicit val encoderReporting:          JsonEncoder[Reporting]          = DeriveJsonEncoder.gen
  implicit val encoderSelectOption:       JsonEncoder[SelectOption]       = DeriveJsonEncoder.gen
  implicit val encoderConstraints:        JsonEncoder[Constraints]        = DeriveJsonEncoder.gen
  implicit val encoderPolicyMode:         JsonEncoder[PolicyMode]         = JsonEncoder[String].contramap(_.name)
  implicit lazy val encoderMethodElem:    JsonEncoder[MethodItem]         = DeriveJsonEncoder.gen
  implicit val encoderTechniqueParameter: JsonEncoder[TechniqueParameter] = DeriveJsonEncoder.gen
  implicit val encoderTechnique:          JsonEncoder[Technique]          = DeriveJsonEncoder.gen
  implicit val encoderEditorTechnique:    JsonEncoder[EditorTechnique]    = JsonEncoder[Technique].contramap(fromEditorTechnique(_))

  implicit val decoderBundleName:         JsonDecoder[BundleName]         = JsonDecoder[String].map(BundleName.apply)
  implicit val decoderParameterId:        JsonDecoder[ParameterId]        = JsonDecoder[String].map(ParameterId.apply)
  implicit val decoderFieldParameterId:   JsonFieldDecoder[ParameterId]   = JsonFieldDecoder[String].map(ParameterId.apply)
  implicit val decoderVersion:            JsonDecoder[Version]            = JsonDecoder[String].map(s => new Version(s))
  implicit val decoderReporting:          JsonDecoder[Reporting]          = DeriveJsonDecoder.gen
  implicit val decoderSelectOption:       JsonDecoder[SelectOption]       =
    JsonDecoder[String].map(SelectOption(_, None)).orElse(DeriveJsonDecoder.gen)
  implicit val decoderConstraints:        JsonDecoder[Constraints]        = DeriveJsonDecoder.gen
  implicit val decoderTechniqueParameter: JsonDecoder[TechniqueParameter] = DeriveJsonDecoder.gen
  implicit val decoderPolicyMode:         JsonDecoder[PolicyMode]         = JsonDecoder[String].mapOrFail(PolicyMode.parse(_) match {
    case Left(err) => Left(err.fullMsg)
    case Right(r)  => Right(r)
  })
  implicit lazy val decoderMethodElem:    JsonDecoder[MethodItem]         = DeriveJsonDecoder.gen
  implicit val decoderTechnique:          JsonDecoder[Technique]          = DeriveJsonDecoder.gen

  implicit def decoderEditorTechnique(implicit stringUuidGenerator: StringUuidGenerator): JsonDecoder[EditorTechnique] =
    JsonDecoder[Technique].mapOrFail(toEditorTechnique(_, stringUuidGenerator))

  // ell the following methods are utilities for `decoderEditorTechnique`

  private def toEditorTechnique(
      technique:           Technique,
      stringUuidGenerator: StringUuidGenerator
  ): Either[String, EditorTechnique] = {
    (for {
      items <- technique.items.accumulatePure(toMethodElem(_, stringUuidGenerator))
    } yield {
      EditorTechnique(
        technique.id,
        technique.version,
        technique.name,
        technique.category.getOrElse(UserTechniqueCategory.path),
        items,
        technique.description.getOrElse(""),
        technique.documentation.getOrElse(""),
        technique.params.getOrElse(Nil).map(toTechniqueParameter),
        Seq(),
        technique.tags.getOrElse(Map()),
        technique.policy_types,
        None,
        technique.security
      )
    }).left.map(acc => acc.fullMsg).flatMap(t => EditorTechnique.checkPathSafety(t).left.map(_.msg).map(_ => t))
  }

  private def toMethodElem(item: MethodItem, stringUuidGenerator: StringUuidGenerator): PureResult[MethodElem] = {
    def toReportingLogic(reporting: Reporting): PureResult[ReportingLogic] = {
      ReportingLogic.parse(reporting.mode ++ (reporting.id.map(":" ++ _).getOrElse("")))
    }

    item.items match {
      case Some(items) =>
        for {
          reporting <- item.reporting.map(toReportingLogic).getOrElse(Right(WeightedReport))
          items     <- items.accumulatePure(toMethodElem(_, stringUuidGenerator))
        } yield {
          MethodBlock(
            item.id.getOrElse(stringUuidGenerator.newUuid),
            item.name.getOrElse(""),
            reporting,
            item.condition.getOrElse(""),
            items,
            item.policy_mode_override,
            item.foreach,
            item.foreach_name
          )
        }
      case None        =>
        item.method match {
          case Some(method) =>
            Right(
              MethodCall(
                BundleName(method),
                item.id.getOrElse(stringUuidGenerator.newUuid),
                item.params.getOrElse(Map()),
                item.condition.getOrElse(""),
                item.name.getOrElse(method),
                // boolean for "disableReporting"
                item.reporting.map(_.mode == "disabled").getOrElse(false),
                item.policy_mode_override,
                item.foreach,
                item.foreach_name
              )
            )
          case None         => Left(Consistancy("error"))

        }

    }
  }

  private def fromEditorTechnique(technique: EditorTechnique): Technique = {
    Technique(
      technique.id,
      technique.name,
      technique.version,
      if (technique.description.isEmpty) {
        None
      } else {
        Some(technique.description)
      },
      if (technique.documentation.isEmpty) None else Some(technique.documentation),
      if (technique.tags.isEmpty) None else Some(technique.tags),
      Some(technique.category),
      if (technique.parameters.isEmpty) {
        None
      } else {
        Some(technique.parameters.map(fromJsonParam).toList)
      },
      technique.calls.map(fromJsonMethodElem).toList,
      technique.policyTypes,
      technique.security
    )
  }

  private def fromJsonParam(techniqueParameter: com.normation.rudder.ncf.TechniqueParameter): TechniqueParameter = {
    TechniqueParameter(
      techniqueParameter.id,
      techniqueParameter.name,
      techniqueParameter.description,
      techniqueParameter.documentation,
      techniqueParameter.constraints
        .getOrElse(Constraints(None, None, None, None, None, None, None))
        .copy(allowEmpty = Some(techniqueParameter.mayBeEmpty))
    )
  }

  private def toTechniqueParameter(techniqueParameter: TechniqueParameter): com.normation.rudder.ncf.TechniqueParameter = {
    com.normation.rudder.ncf.TechniqueParameter(
      techniqueParameter.id,
      techniqueParameter.name,
      techniqueParameter.description,
      techniqueParameter.documentation,
      techniqueParameter.constraints.allowEmpty.getOrElse(false),
      Some(techniqueParameter.constraints)
    )
  }

  private def fromJsonMethodElem(methodElem: MethodElem): MethodItem = {
    def toReporting(logic: ReportingLogic): Reporting = {
      import ReportingLogic.*
      logic match {
        case FocusReport(component)                                                        =>
          Reporting(
            FocusReport.key,
            Some(component)
          )
        case WeightedReport | FocusWorst | WorstReportWeightedOne | WorstReportWeightedSum =>
          Reporting(logic.value, None)
      }
    }

    methodElem match {
      case MethodBlock(id, name, reportingLogic, condition, items, policyMode, foreach, foreachName)               =>
        MethodItem(
          Some(id),
          Some(name),
          Some(toReporting(reportingLogic)),
          if (condition.isEmpty) None else Some(condition),
          None,
          None,
          None,
          Some(items.map(fromJsonMethodElem)),
          policyMode,
          foreach,
          foreachName
        )
      case MethodCall(method, id, parameters, condition, name, disableReporting, policyMode, foreach, foreachName) =>
        MethodItem(
          Some(id),
          Some(name),
          if (disableReporting) Some(Reporting("disabled", None)) else None,
          if (condition.isEmpty) None else Some(condition),
          None,
          Some(method.value),
          Some(parameters),
          None,
          policyMode,
          foreach,
          foreachName
        )
    }
  }
}

class YamlTechniqueSerializer(resourceFileService: ResourceFileService, implicit val stringUuidGenerator: StringUuidGenerator) { // be careful, the decoder derives values from yaml which does not know about Technique Resource - see companion class

  import YamlTechniqueSerializer.*

  // shortcut to avoid having to import yamlOps / toIO, but can be avoided
  def toYml(technique: Technique): IOResult[String] = technique.toYaml().toIO

  def toYml(technique: EditorTechnique): Either[String, String] = technique.toYaml()

  def fromYml(yaml: String): Either[String, Technique] = yaml.fromYaml[Technique]

  def fromYml(technique: Technique): Either[String, EditorTechnique] = toEditorTechnique(technique, stringUuidGenerator)

  def yamlToEditorTechnique(yaml: String): IOResult[Either[String, EditorTechnique]] = {
    (for {
      t         <- yaml.fromYaml[EditorTechnique].left.map(YamlTechniqueParsingError(_)).toIO
      resources <- resourceFileService.getResources(t)
    } yield {
      Right(t.copy(resources = resources))
    }).catchSome { case err: YamlTechniqueParsingError => Left(err.msg).succeed }
  }
}
