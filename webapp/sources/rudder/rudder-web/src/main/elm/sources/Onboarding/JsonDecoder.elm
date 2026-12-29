module Onboarding.JsonDecoder exposing (decodeGetAccountSettings, decodeGetPluginsWithLicense, decodeSetupDone)

import Json.Decode exposing (Decoder, andThen, at, bool, fail, int, list, map, maybe, string, succeed)
import Json.Decode.Extra exposing (datetime)
import Json.Decode.Pipeline exposing (optional, required)
import Onboarding.DataTypes exposing (AccountSettings, PluginsWithLicense(..))
import Plugins.JsonDecoder exposing (decodeGetPluginsInfo)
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
