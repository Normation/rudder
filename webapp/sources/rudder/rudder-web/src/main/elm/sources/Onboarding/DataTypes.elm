module Onboarding.DataTypes exposing (..)

import Http
import Plugins.PluginData exposing (LicenseGlobal, Plugin, PluginLicense, PluginMetadata)
import Time exposing (Zone)


type alias Model =
    { contextPath : ContextPath
    , currentTab : Tab
    , zone : Zone
    }


type ContextPath
    = ContextPath String


canSubmitAccountForm : AccountForm -> Bool
canSubmitAccountForm accountForm =
    case accountForm of
        AccountFormValid _ ->
            True

        _ ->
            False


type LicenseInfo
    = PluginLicense PluginLicense
    | NearExpiration String


type alias PluginWithLicense =
    { plugin : Plugin
    , licenseInfo : LicenseInfo
    }


type Tab
    = Loading
    | Welcome
    | ConfigureLicense AccountForm
    | NoLicense
    | Success LicenseGlobal (List PluginWithLicense)


type alias AccountSettings =
    { username : String --- username == License ID
    , password : String
    }


type AccountForm
    = AccountFormEmpty -- init
    | AccountFormInvalid AccountSettings -- either field is blank
    | AccountFormValid AccountSettings -- ready to be submitted
    | AccountFormSaving AccountSettings -- submitting


type PluginsWithLicense
    = NoGlobalLicense
    | PluginList LicenseGlobal (List Plugin)


type Msg
    = ApiCall (Cmd Msg)
    | GetSetupDone (Result Http.Error Bool)
    | GetPluginsInit (Result Http.Error PluginsWithLicense)
    | SkipLicenseConfiguration
    | SetupDoneNoLicense (Result Http.Error Bool)
    | ChooseOnlineConfiguration
    | UpdateAccountSettingsLicenseId String
    | UpdateAccountSettingsPassword String
    | SubmitLicenseCredentials
    | PostAccountSettings (Result Http.Error AccountSettings)
    | GetPlugins (Result Http.Error PluginsWithLicense)
