/*
 *************************************************************************************
 * Copyright 2018 Normation SAS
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

package com.normation.rudder.users

import cats.syntax.either.*
import com.normation.rudder.AuthorizationType
import com.normation.rudder.Rights
import com.normation.rudder.Role
import com.normation.rudder.Role.Custom
import com.normation.rudder.rest.ProviderRoleExtension
import com.normation.rudder.users.UserFileProcessing.ParsedUser
import com.normation.rudder.users.UserPassword.*
import com.normation.utils.DateFormaterService
import io.scalaland.chimney.Transformer
import io.scalaland.chimney.syntax.*
import net.liftweb.common.Logger
import org.apache.commons.lang3.StringUtils
import org.joda.time.DateTime
import org.slf4j.LoggerFactory
import org.springframework.security.crypto.password.PasswordEncoder
import scala.xml.Node
import zio.json.*
import zio.json.ast.Json

/*
 * `tenants` is the raw `tenants` attribute of the user file. Since an absent attribute grants all tenants, an empty
 * one grants none (`TenantAccessGrant.parseList`), the two must survive a rewrite of the file.
 */
case class User(username: String, password: StorableUserPassword, permissions: UserPermissions, tenants: Option[String]) {
  def toNode: Node = <user name={username} password={password.exposeValue()} permissions={permissions.serialize} tenants={
    tenants.orNull
  }/>
}

object User {
  def make(username: String, password: StorableUserPassword, permissions: Set[String], tenants: Option[String]): User = {
    User(username, password, UserPermissions.Unparsed(permissions), tenants)
  }
}

/**
 * Applicative log of interest for Rudder ops.
 */
object UserManagementLogger extends Logger {
  override protected def _logger = LoggerFactory.getLogger("usermanagement")
}

final case class UpdateUserFile(
    username:    String,
    password:    UserPassword,
    permissions: Option[UserPermissions.Parsed]
)

/**
 * State of user permissions, [[Unparsed]] from API, or [[Parsed]] into merged representation of users permissions with:
 * - a set of roles that were parseable from the permissions
 * - a minimal set of authorization types that are complementary to roles and not present yet in the set of roles
 * - a set of unknown permissions that could neither parsed as roles nor authorization types
 */
enum UserPermissions   {
  case Unparsed(permissions: Set[String])
  case Parsed(roles: Set[Role], authz: Set[AuthorizationType], unknown: Set[String])
}
object UserPermissions {
  extension (unparsed: Unparsed) {
    def parsed(using allKnownRoles: Set[Role]): Parsed = {
      // Everything that is not a role is an authz and remaining authz are put into custom role
      val allRolesByName           = allKnownRoles.map(r => r.name -> r).toMap
      val (remaining, parsedRoles) = unparsed.permissions.partitionMap(r => allRolesByName.get(r).toRight(r))

      // no_rights is sent back by the UI along with added roles, we need to filter it to avoid it superseding them,
      // an empty set of permissions already means no rights
      // see https://issues.rudder.io/issues/27211
      val roles             = parsedRoles - Role.NoRights
      val allRoleAuthz      = roles.flatMap(_.rights.authorizationTypes)
      val (unknowns, authz) = remaining.partitionMap(a => {
        AuthorizationType
          .parseRight(a)
          .map(_.filter(!allRoleAuthz.contains(_)))
          .leftMap(_ => a)
      })

      // any_rights is not a valid right not authz, we need to filter it  to avoid redundancy with the administrator role
      // see https://issues.rudder.io/issues/29924
      val unknown = unknowns.filterNot(_ == AuthorizationType.AnyRights.id)
      Parsed(roles, authz.flatten, unknown)
    }
  }

  extension (self: UserPermissions) {
    def serialize: String = {
      val all = {
        self match {
          case Parsed(roles, authz, unknown) => roles.map(_.name) ++ authz.map(_.id) ++ unknown
          case Unparsed(p)                   => p
        }
      }
      all.mkString(",")
    }
  }
}

final case class UpdateUserInfo(
    name:      Option[String],
    email:     Option[String],
    otherInfo: Option[Json.Obj]
) {
  def isEmpty: Boolean = name.isEmpty && email.isEmpty && otherInfo.isEmpty
}

object Serialisation {

  implicit val dateTime:                     JsonEncoder[DateTime]              = DateFormaterService.json.encoderDateTime
  implicit val userStatusEncoder:            JsonEncoder[UserStatus]            = JsonEncoder[String].contramap(_.value)
  implicit val providerRoleExtensionEncoder: JsonEncoder[ProviderRoleExtension] =
    JsonEncoder[String].contramap(_.name)
  implicit val passwordEncoderTypeEncoder:   JsonEncoder[PasswordEncoderType]   = JsonEncoder[String].contramap(_.name)

  implicit val updateUserInfoDecoder: JsonDecoder[UpdateUserInfo] = DeriveJsonDecoder.gen[UpdateUserInfo]
  implicit val updateUserInfoEncoder: JsonEncoder[UpdateUserInfo] = DeriveJsonEncoder.gen[UpdateUserInfo]

  implicit val jsonUserFormDataDecoder:       JsonDecoder[JsonUserFormData]       = DeriveJsonDecoder.gen[JsonUserFormData]
  implicit val jsonRoleAuthorizationsDecoder: JsonDecoder[JsonRoleAuthorizations] = DeriveJsonDecoder.gen[JsonRoleAuthorizations]

  implicit val jsonRightsEncoder:           JsonEncoder[JsonRights]           =
    JsonEncoder[List[String]].contramap(_.authorizationTypes.toList.sorted)
  implicit val jsonRolesEncoder:            JsonEncoder[JsonRoles]            = JsonEncoder[Set[String]].contramap(_.roles)
  implicit val jsonProviderInfoEncoder:     JsonEncoder[JsonProviderInfo]     = DeriveJsonEncoder.gen[JsonProviderInfo]
  implicit val jsonUserEncoder:             JsonEncoder[JsonUser]             = DeriveJsonEncoder.gen[JsonUser]
  implicit val jsonUpdatedUserInfoEncoder:  JsonEncoder[JsonUpdatedUserInfo]  = DeriveJsonEncoder.gen[JsonUpdatedUserInfo]
  implicit val jsonStatusEncoder:           JsonEncoder[JsonStatus]           = DeriveJsonEncoder.gen[JsonStatus]
  implicit val jsonProviderPropertyEncoder: JsonEncoder[JsonProviderProperty] = DeriveJsonEncoder.gen[JsonProviderProperty]
  implicit val jsonAuthConfigEncoder:       JsonEncoder[JsonAuthConfig]       = DeriveJsonEncoder.gen[JsonAuthConfig]
  implicit val jsonRoleEncoder:             JsonEncoder[JsonRole]             = DeriveJsonEncoder.gen[JsonRole]
  implicit val jsonInternalUserDataEncoder: JsonEncoder[JsonInternalUserData] = DeriveJsonEncoder.gen[JsonInternalUserData]
  implicit val jsonAddedUserDataEncoder:    JsonEncoder[JsonAddedUserData]    = DeriveJsonEncoder.gen[JsonAddedUserData]
  implicit val jsonAddedUserEncoder:        JsonEncoder[JsonAddedUser]        = DeriveJsonEncoder.gen[JsonAddedUser]
  implicit val jsonUpdatedUserEncoder:      JsonEncoder[JsonUpdatedUser]      = DeriveJsonEncoder.gen[JsonUpdatedUser]
  implicit val jsonUsernameEncoder:         JsonEncoder[JsonUsername]         = DeriveJsonEncoder.gen[JsonUsername]
  implicit val jsonDeletedUserEncoder:      JsonEncoder[JsonDeletedUser]      = DeriveJsonEncoder.gen[JsonDeletedUser]
  implicit val jsonReloadStatusEncoder:     JsonEncoder[JsonReloadStatus]     = DeriveJsonEncoder.gen[JsonReloadStatus]
  implicit val jsonReloadResultEncoder:     JsonEncoder[JsonReloadResult]     = DeriveJsonEncoder.gen[JsonReloadResult]
  implicit val jsonRoleCoverageEncoder:     JsonEncoder[JsonRoleCoverage]     = DeriveJsonEncoder.gen[JsonRoleCoverage]
  implicit val jsonCoverageEncoder:         JsonEncoder[JsonCoverage]         = DeriveJsonEncoder.gen[JsonCoverage]
}

final case class JsonAuthConfig(
    roleListOverride:       ProviderRoleExtension,
    authenticationBackends: Set[String],
    providerProperties:     Map[String, JsonProviderProperty],
    users:                  List[JsonUser],
    tenantsEnabled:         Boolean,
    otpEnabled:             Boolean,
    digest:                 PasswordEncoderType = PasswordEncoderType.DEFAULT // default value
)

final case class JsonProviderProperty(
    @jsonField("roleListOverride") providerRoleExtension: ProviderRoleExtension
)
object JsonProviderProperty {
  implicit val transformer: Transformer[ProviderRoleExtension, JsonProviderProperty] = roleExtension =>
    JsonProviderProperty(providerRoleExtension = roleExtension)
}

final case class JsonRoles(
    roles: Set[String]
) extends AnyVal {
  def ++(other: JsonRoles): JsonRoles = JsonRoles(roles ++ other.roles)
}

object JsonRoles {
  val empty: JsonRoles = JsonRoles(Set.empty)
}

// Mapping of Rights
final case class JsonRights(
    authorizationTypes: Set[String]
) extends AnyVal {
  def ++(other: JsonRights): JsonRights = JsonRights(authorizationTypes ++ other.authorizationTypes)
}

object JsonRights {
  implicit val transformer: Transformer[Rights, JsonRights] = {
    case rights if rights == Rights.NoRights => JsonRights.empty
    case rights                              => JsonRights(rights.authorizationTypes.map(_.id))
  }

  // We don't want to send "no_rights" for now, as it is not yet handled back as an empty set of rights when updating a user
  val empty:     JsonRights = JsonRights(Set.empty)
  val AnyRights: JsonRights = Rights.AnyRights.transformInto[JsonRights]
}

final case class JsonProviderInfo(
    provider:     String,
    authz:        JsonRights,
    roles:        JsonRoles,
    customRights: JsonRights
)

object JsonProviderInfo {
  def from(userRoles: Set[Role], authz: Rights, provider: String)(implicit
      allRoles: Set[Role]
  ): JsonProviderInfo = {
    val (_, customUserRights) = {
      UserManagementService
        .computeRoleCoverage(allRoles, authz.authorizationTypes)
        .getOrElse(Set.empty)
        .partitionMap {
          case Custom(customRights) => Right(customRights.authorizationTypes)
          case r                    => Left(r)
        }
    }

    // custom anonymous roles and permissions are already inside roleCoverage and customRights fields
    val roles = userRoles.filter {
      case _: Custom => false
      case _ => true
    }.map(_.name)

    JsonProviderInfo(
      provider,
      authz.transformInto[JsonRights],
      JsonRoles(roles),
      Rights(customUserRights.flatten).transformInto[JsonRights]
    )
  }
}

final case class JsonUser(
    @jsonField("login") id:          String,
    name:                            Option[String],
    email:                           Option[String],
    otherInfo:                       Json.Obj,
    status:                          UserStatus,
    authz:                           JsonRights,
    @jsonField("permissions") roles: JsonRoles,
    rolesCoverage:                   JsonRoles,
    customRights:                    JsonRights,
    providers:                       List[String],
    providersInfo:                   Map[String, JsonProviderInfo],
    tenants:                         String,
    lastLogin:                       Option[DateTime],
    previousLogin:                   Option[DateTime],
    otpStatus:                       TotpUserStatus
) {
  def merge(providerInfo: JsonProviderInfo): JsonUser = {
    JsonUser(
      id,
      name,
      email,
      otherInfo,
      status,
      providersInfo + (providerInfo.provider -> providerInfo),
      tenants,
      lastLogin,
      previousLogin,
      otpStatus
    )
  }

  /**
    * Only add the provider info but do not take it into account in roles and rights
    */
  def addProviderInfo(providerInfo: JsonProviderInfo): JsonUser = {
    // TODO: The list is not ordered so we can just append
    copy(providers = providers :+ providerInfo.provider, providersInfo = providersInfo + (providerInfo.provider -> providerInfo))
  }

  /**
    * Compute the role coverage, provided a current user and all known roles.
    * Roles will not be changed so it should be computed on a JsonUser where all users roles are already there.
    */
  def withRoleCoverage(u: RudderUserDetail)(implicit allRoles: Set[Role]): JsonUser = {
    val (allUserRoles, customUserRights) = {
      UserManagementService
        .computeRoleCoverage(allRoles, u.authz.authorizationTypes)
        .getOrElse(Set.empty)
        .partitionMap {
          case Custom(customRights) => Right(customRights.authorizationTypes)
          case r                    => Left(r)
        }
    }

    copy(
      rolesCoverage = JsonRoles(allUserRoles.map(_.name)),
      customRights = Rights(customUserRights.flatten).transformInto[JsonRights]
    )
  }
}

object JsonUser {
  implicit private[JsonUser] val roleTransformer: Transformer[Role, String] = _.name

  def noRights(
      username:      String,
      name:          Option[String],
      email:         Option[String],
      otherInfo:     Json.Obj,
      status:        UserStatus,
      providersInfo: Map[String, JsonProviderInfo],
      tenants:       String,
      lastLogin:     Option[DateTime],
      previousLogin: Option[DateTime],
      otpStatus:     TotpUserStatus
  ): JsonUser = {
    JsonUser(
      username,
      name,
      email,
      otherInfo,
      status,
      JsonRights.empty,
      JsonRoles.empty,
      JsonRoles.empty,
      JsonRights.empty,
      providersInfo.keys.toList,
      providersInfo,
      tenants,
      lastLogin,
      previousLogin,
      otpStatus
    )
  }
  def anyRights(
      username:      String,
      name:          Option[String],
      email:         Option[String],
      otherInfo:     Json.Obj,
      status:        UserStatus,
      providersInfo: Map[String, JsonProviderInfo],
      tenants:       String,
      lastLogin:     Option[DateTime],
      previousLogin: Option[DateTime],
      otpStatus:     TotpUserStatus
  ): JsonUser = {
    JsonUser(
      username,
      name,
      email,
      otherInfo,
      status,
      JsonRights.AnyRights,
      JsonRoles(Set(Role.Administrator.name)),
      JsonRoles(Set(Role.Administrator.name)),
      JsonRights.empty,
      providersInfo.keys.toList,
      providersInfo,
      tenants,
      lastLogin,
      previousLogin,
      otpStatus
    )
  }

  // Main constructor which aggregates providers info to merge all serialized roles and authz
  def apply(
      id:            String,
      name:          Option[String],
      email:         Option[String],
      otherInfo:     Json.Obj,
      status:        UserStatus,
      providersInfo: Map[String, JsonProviderInfo],
      tenants:       String,
      lastLogin:     Option[DateTime],
      previousLogin: Option[DateTime],
      otpStatus:     TotpUserStatus
  ): JsonUser = {
    val authz        = providersInfo.values.map(_.authz).foldLeft(JsonRights.empty)(_ ++ _)
    val roles        = providersInfo.values.map(_.roles).foldLeft(JsonRoles.empty)(_ ++ _)
    val customRights = providersInfo.values.map(_.customRights).foldLeft(JsonRights.empty)(_ ++ _)

    JsonUser(
      id,
      name,
      email,
      otherInfo,
      status,
      authz,
      roles,
      roles,
      customRights,
      providersInfo.keys.toList,
      providersInfo,
      tenants,
      lastLogin,
      previousLogin,
      otpStatus
    )
  }
}

final case class JsonRole(
    @jsonField("id") name: String,
    rights:                List[String]
)

final case class JsonReloadResult(reload: JsonReloadStatus)

object JsonReloadResult  {
  val Done = JsonReloadResult(JsonReloadStatus("Done"))
}
final case class JsonReloadStatus(status: String)

final case class JsonAddedUserData(
    username:    String,
    password:    String,
    permissions: List[String],
    name:        Option[String],
    email:       Option[String],
    otherInfo:   Option[Json.Obj]
)
object JsonAddedUserData {
  implicit val transformer: Transformer[JsonUserFormData, JsonAddedUserData] = {
    Transformer
      .define[JsonUserFormData, JsonAddedUserData]
      .withFieldComputed(_.permissions, _.permissions.getOrElse(List.empty))
      .buildTransformer
  }
}

final case class JsonInternalUserData(
    username:    String,
    password:    String,
    permissions: List[String]
)

object JsonInternalUserData {
  // safe transformation by default does not copy the password to avoid exposing it
  // to expose the password in the JSON, create an unsafe transformer or copy it
  implicit val transformerParsedUser: Transformer[ParsedUser, JsonInternalUserData] = {
    Transformer
      .define[ParsedUser, JsonInternalUserData]
      .withFieldRenamed(_.name, _.username)
      .withFieldConst(_.password, "")
      .buildTransformer
  }
}

final case class JsonAddedUser(
    addedUser: JsonAddedUserData
)
object JsonAddedUser        {
  implicit val transformer: Transformer[JsonUserFormData, JsonAddedUser] = (u: JsonUserFormData) =>
    JsonAddedUser(u.transformInto[JsonAddedUserData])
}

final case class JsonUpdatedUser(
    updatedUser: JsonInternalUserData
) {
  def withPassword(password: String): JsonUpdatedUser = JsonUpdatedUser(updatedUser.copy(password = password))
}
object JsonUpdatedUser      {
  implicit val transformerParsedUser: Transformer[ParsedUser, JsonUpdatedUser] = (u: ParsedUser) =>
    JsonUpdatedUser(u.transformInto[JsonInternalUserData])
}

final case class JsonUpdatedUserInfo(
    updatedUser: UpdateUserInfo
)
object JsonUpdatedUserInfo  {
  implicit val transformer: Transformer[UpdateUserInfo, JsonUpdatedUserInfo] =
    JsonUpdatedUserInfo(_)
}

final case class JsonUsername(
    username: String
)

final case class JsonDeletedUser(
    deletedUser: JsonUsername
)
object JsonDeletedUser      {
  implicit val usernameTransformer: Transformer[String, JsonUsername]    = JsonUsername(_)
  implicit val transformer:         Transformer[String, JsonDeletedUser] = (s: String) => JsonDeletedUser(s.transformInto[JsonUsername])
}

final case class JsonStatus(
    status: UserStatus
)

final case class JsonUserFormData(
    username:    String,
    password:    String,
    permissions: Option[List[String]],
    isPreHashed: Boolean,
    name:        Option[String],
    email:       Option[String],
    otherInfo:   Option[Json.Obj]
)

object JsonUserFormData {
  given (using encoder: PasswordEncoder): UserPasswordEncoder[SecretUserPassword] = encoder.encode(_)

  /*
   * A blank password means "keep the password unchanged"
   */
  private def isPasswordUnchanged(json: JsonUserFormData): Boolean = StringUtils.isBlank(json.password)

  // used to create a user directly, bypassing permissions parsing, hashing password directly
  // consequence is that permissions are not parsed and normalized as in update, and file users get exact same permissions as passed
  given transformer(using passwordEncoder: UserPasswordEncoder[SecretUserPassword]): Transformer[JsonUserFormData, User]           = {
    Transformer
      .define[JsonUserFormData, User]
      .withFieldComputed(
        _.password,
        json => {
          if (isPasswordUnchanged(json)) UserPassword.unknown
          else if (json.isPreHashed) UserPassword.unsafeHashed(json.password)
          else UserPassword.fromSecret(json.password).transformInto[HashedUserPassword]
        }
      )
      .withFieldComputed(
        _.permissions,
        _.permissions.map(p => UserPermissions.Unparsed(p.toSet)).getOrElse(UserPermissions.Unparsed(Set.empty))
      )
      .withFieldConst(_.tenants, None)
      .buildTransformer
  }
  given transformerUpdateUser(using allRoles: Set[Role]):                            Transformer[JsonUserFormData, UpdateUserFile] = {
    Transformer
      .define[JsonUserFormData, UpdateUserFile]
      .withFieldComputed(
        _.password,
        json => {
          if (isPasswordUnchanged(json)) UserPassword.unknown
          else if (json.isPreHashed) UserPassword.unsafeHashed(json.password)
          else UserPassword.fromSecret(json.password)
        }
      )
      .withFieldComputed(
        _.permissions,
        _.permissions
          .map[UserPermissions.Unparsed](p => UserPermissions.Unparsed(p.toSet))
          .map(_.parsed)
      )
      .buildTransformer
  }
  given transformerUpdateUserInfo:                                                   Transformer[JsonUserFormData, UpdateUserInfo] =
    Transformer.define[JsonUserFormData, UpdateUserInfo].enableOptionDefaultsToNone.buildTransformer
}

final case class JsonCoverage(
    coverage: JsonRoleCoverage
)
object JsonCoverage     {
  implicit val transformer: Transformer[(Set[Role], Set[Custom]), JsonCoverage] = (x: (Set[Role], Set[Custom])) =>
    x.transformInto[JsonRoleCoverage].transformInto[JsonCoverage](using coverage => JsonCoverage(coverage))
}

final case class JsonRoleCoverage(
    permissions: Set[String],
    custom:      List[String]
)

object JsonRoleCoverage {
  implicit private[JsonRoleCoverage] val roleTransformer:        Transformer[Role, String]              = _.name
  implicit private[JsonRoleCoverage] val customRolesTransformer: Transformer[Set[Custom], List[String]] =
    _.flatMap(_.rights.authorizationTypes.map(_.id)).toList.sorted

  implicit val transformer: Transformer[(Set[Role], Set[Custom]), JsonRoleCoverage] =
    Transformer.derive[(Set[Role], Set[Custom]), JsonRoleCoverage]
}

final case class JsonRoleAuthorizations(
    permissions: List[String],
    authz:       List[String]
)
