module Onboarding.JsonDecoder exposing (decodeGetAccountSettings, decodeGetPluginsWithLicense, decodeSetupDone)

import Json.Decode exposing (Decoder, andThen, at, bool, fail, int, list, map, maybe, string, succeed)
import Json.Decode.Extra exposing (datetime)
import Json.Decode.Pipeline exposing (optional, required)
import Onboarding.DataTypes exposing (AccountSettings, PluginsWithLicense(..))
import Plugins.PluginData exposing (DateCount, LicenseGlobal, LicenseInfo, PluginInfo, PluginInfoError, PluginMetadata, PluginStatus(..), PluginType(..), PluginsInfo, toPlugin)


decodeGetAccountSettings : Decoder AccountSettings
decodeGetAccountSettings =
    at [ "data" ] decodeAccountSettings


decodeAccountSettings : Decoder AccountSettings
decodeAccountSettings =
    succeed AccountSettings
        |> optional "username" string ""
        |> optional "password" string ""


decodeSetupDone : Decoder Bool
decodeSetupDone =
    at [ "data", "settings", "rudder_setup_done" ] bool



-- GET /pluginsinternal


noGlobalLicense : LicenseGlobal
noGlobalLicense =
    { licensees = Nothing
    , startDate = Nothing
    , endDates = Nothing
    , maxNodes = Nothing
    }


decodeGetPluginsWithLicense : Decoder PluginsWithLicense
decodeGetPluginsWithLicense =
    map
        (\{ license, plugins } ->
            case license of
                Nothing ->
                    NoGlobalLicense

                Just l ->
                    if l == noGlobalLicense then
                        NoGlobalLicense

                    else
                        PluginList l (List.map toPlugin plugins)
        )
        decodeGetPluginsInfo


decodeGetPluginsInfo : Decoder PluginsInfo
decodeGetPluginsInfo =
    at [ "data" ] decodePluginsInfo


decodePluginsInfo : Decoder PluginsInfo
decodePluginsInfo =
    succeed PluginsInfo
        |> optional "license" (maybe decodeLicenseGlobal) Nothing
        |> required "plugins" (list decodePluginInfo)


decodeLicenseGlobal : Decoder LicenseGlobal
decodeLicenseGlobal =
    succeed LicenseGlobal
        |> optional "licensees" (maybe (list string)) Nothing
        |> optional "startDate" (maybe datetime) Nothing
        |> optional "endDates" (maybe (list decodeDateCount)) Nothing
        |> optional "maxNodes" (maybe int) Nothing


decodePluginInfo : Decoder PluginInfo
decodePluginInfo =
    succeed PluginInfo
        |> required "id" string
        |> required "name" string
        |> required "description" string
        |> required "abiVersion" string
        |> required "pluginVersion" string
        |> required "version" string
        |> required "pluginType" decodePluginType
        |> required "errors" (list decodePluginError)
        |> required "status" decodePluginStatus
        |> optional "statusMessage" (maybe string) Nothing
        |> optional "license" (maybe decodeLicenseInfo) Nothing


decodePluginType : Decoder PluginType
decodePluginType =
    string
        |> andThen
            (\s ->
                case s of
                    "webapp" ->
                        succeed Webapp

                    "integration" ->
                        succeed Integration

                    _ ->
                        fail ("Unknown PluginType: " ++ s)
            )


decodePluginStatus : Decoder PluginStatus
decodePluginStatus =
    string
        |> andThen
            (\s ->
                case s of
                    "enabled" ->
                        succeed StatusEnabled

                    "disabled" ->
                        succeed StatusDisabled

                    "uninstalled" ->
                        succeed StatusUninstalled

                    _ ->
                        fail ("Unknown PluginStatus: " ++ s)
            )


decodeLicenseInfo : Decoder LicenseInfo
decodeLicenseInfo =
    succeed LicenseInfo
        |> required "licensee" string
        |> optional "allowedNodesNumber" (maybe int) Nothing
        |> optional "supportedVersions" (maybe string) Nothing
        |> required "startDate" datetime
        |> required "endDate" datetime


decodeDateCount : Decoder DateCount
decodeDateCount =
    succeed DateCount
        |> required "date" datetime
        |> required "count" int


decodePluginError : Decoder PluginInfoError
decodePluginError =
    succeed PluginInfoError
        |> required "error" string
        |> required "message" string
