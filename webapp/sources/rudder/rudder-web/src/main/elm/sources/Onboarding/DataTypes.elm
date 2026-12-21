module Onboarding.DataTypes exposing (..)

import Http
import Onboarding.PluginData exposing (LicenseGlobal, Plugin, PluginMetadata)


type alias Model =
    { contextPath : String
    , currentTab : Tab
    }


type Tab
    = Loading
    | Welcome
    | ConfigureLicense AccountSettings
    | NoLicense
    | Offline
    | Success LicenseGlobal (List Plugin)


type alias AccountSettings =
    { username : Maybe String --- username == License ID
    , password : Maybe String
    }


type Msg
    = ApiCall (Cmd Msg)
    | GetSetupDone (Result Http.Error Bool)
    | GetPluginsInit (Result Http.Error PluginMetadata)
    | SkipLicenseConfiguration
    | SetupDoneNoLicense (Result Http.Error Bool)
    | ChooseOnlineConfiguration
    | CheckAccessToRepository (Result Http.Error String)
    | UpdateAccountSettingsLicenseId String
    | UpdateAccountSettingsPassword String
    | SubmitLicenseCredentials
    | PostAccountSettings (Result Http.Error AccountSettings) {- | PostMetricsSettings (Result Error MetricsState   ) -}
    | GetPlugins (Result Http.Error PluginMetadata)
