module Plugins.PluginData exposing (..)

import List.Extra
import Maybe.Extra
import Ordering exposing (Ordering)
import Time exposing (Posix)


type alias PluginId =
    String


type alias PluginMetadata =
    { license : Maybe LicenseGlobal
    , plugins : List Plugin
    }


type PluginCalloutError
    = CalloutWarning String
    | CalloutError String


type alias Plugin =
    { id : PluginId
    , name : String
    , pluginType : PluginType
    , installStatus : InstallStatus
    , docLink : String
    , description : String
    , version : String
    , licenseStatus : LicenseStatus
    , noLicense : Bool
    , errors : List PluginCalloutError
    , category : PluginCategoryName
    , friendlyName : String
    }


type PluginType
    = Webapp
    | Integration


type InstallStatus
    = Installed ActivationStatus
    | Uninstalled


type ActivationStatus
    = Enabled
    | Disabled


type alias PluginLicense =
    { startDate : Posix
    , endDate : Posix
    }


type PluginCategoryName
    = PatchManagement
    | SecurityBenchmarks
    | CISBenchmarks
    | Enterprise
    | ThirdPartyIntegrations
    | UnknownCategory


{-| The license determines the view of a plugin, and the logic of action and selection.
Apart from a valid license, there are many other statuses each displayed differently.
The case of InvalidLicense leads to plugins not being actionable, when it is expired/invalidated/missing...
-}
type LicenseStatus
    = ValidLicense PluginLicense
    | InvalidLicense String
    | NearExpirationLicense String
    | WithoutLicense


{-| The API representation of the Plugin
-}
type alias PluginInfo =
    { id : PluginId
    , name : String
    , description : String
    , abiVersion : String
    , pluginVersion : String
    , version : String
    , pluginType : PluginType
    , errors : List PluginInfoError
    , status : PluginStatus
    , statusMessage : Maybe String
    , license : Maybe LicenseInfo
    }


type alias PluginsInfo =
    { license : Maybe LicenseGlobal
    , plugins : List PluginInfo
    }


type alias LicenseGlobal =
    { licensees : Maybe (List String)
    , startDate : Maybe Posix
    , endDates : Maybe (List DateCount)
    , maxNodes : Maybe Int
    }


type alias DateCount =
    { date : Posix
    , count : Int
    }


type PluginStatus
    = StatusEnabled
    | StatusDisabled
    | StatusUninstalled


type alias LicenseInfo =
    { licensee : String
    , maxNodes : Maybe Int
    , minVersion : String
    , maxVersion : String
    , startDate : Posix
    , endDate : Posix
    }


type alias PluginInfoError =
    { error : String
    , message : String
    }


toPlugin : PluginInfo -> Plugin
toPlugin { id, name, abiVersion, pluginType, description, status, statusMessage, pluginVersion, errors, license } =
    let
        installStatus =
            toInstallStatus status

        -- statusMessage indicates the reason of disabling when the status is disabled
        statusDisabledReason =
            statusMessage |> Maybe.Extra.filter (\_ -> installStatus == Installed Disabled)

        ( noLicenseError, licenseErrorStatus ) =
            findLicenseStatus (Maybe.map toPluginLicense license) errors

        -- a plugin disabled in the webapp cannot be used, whatever its license errors say
        ( noLicense, licenseStatus ) =
            case statusDisabledReason of
                Just reason ->
                    ( False, InvalidLicense reason )

                Nothing ->
                    ( noLicenseError, licenseErrorStatus )
    in
    { id = id
    , name = name
    , pluginType = pluginType
    , installStatus = installStatus
    , docLink = docLink { id = id, abiVersion = abiVersion }
    , description = description
    , version = pluginVersion
    , licenseStatus = licenseStatus
    , noLicense = noLicense
    , errors =
        ([ toLicenseStatusCallout licenseErrorStatus
         , findAbiVersionError errors
         ]
            |> List.filterMap identity
            |> List.sortWith pluginCalloutErrorOrdering
        )
            -- the reason for disabling the plugin does not replace the license errors, it is displayed after them
            ++ (statusDisabledReason |> Maybe.map CalloutError |> Maybe.Extra.toList)
    , category = id |> pluginCategoryTmp
    , friendlyName = id |> pluginFriendlyNameTmp
    }


pluginCategoryTmp : String -> PluginCategoryName
pluginCategoryTmp pluginId =
    case pluginId of
        "api-authorizations" ->
            Enterprise

        "auth-backends" ->
            Enterprise

        "benchmark-cis-debian-11" ->
            CISBenchmarks

        "benchmark-cis-rhel-8" ->
            CISBenchmarks

        "benchmark-cis-rhel-9" ->
            CISBenchmarks

        "benchmark-cis-ubuntu-22-04" ->
            CISBenchmarks

        "branding" ->
            Enterprise

        "centreon" ->
            ThirdPartyIntegrations

        "change-validation" ->
            Enterprise

        "consul" ->
            ThirdPartyIntegrations

        "cve" ->
            PatchManagement

        "datasources" ->
            Enterprise

        "dsc" ->
            Enterprise

        "glpi" ->
            ThirdPartyIntegrations

        "multi-tenants" ->
            Enterprise

        "node-external-reports" ->
            Enterprise

        "notify" ->
            Enterprise

        "openscap" ->
            ThirdPartyIntegrations

        "scale-out-relay" ->
            Enterprise

        "secret-management" ->
            Enterprise

        "security-benchmarks" ->
            SecurityBenchmarks

        "system-updates" ->
            PatchManagement

        "vault" ->
            ThirdPartyIntegrations

        "zabbix" ->
            ThirdPartyIntegrations

        _ ->
            UnknownCategory


pluginFriendlyNameTmp : String -> String
pluginFriendlyNameTmp pluginId =
    case pluginId of
        "api-authorizations" ->
            "Fine-grained API ACLs"

        "auth-backends" ->
            "External authentication (OIDC/AD/LDAP)"

        "benchmark-cis-debian-11" ->
            "CIS Debian 11 benchmark"

        "benchmark-cis-debian-12" ->
            "CIS Debian 12 benchmark"

        "benchmark-cis-rhel-8" ->
            "CIS RHEL 8 benchmark"

        "benchmark-cis-rhel-9" ->
            "CIS RHEL 9 benchmark"

        "benchmark-cis-ubuntu-20-04" ->
            "CIS Ubuntu 20.04 LTS benchmark"

        "benchmark-cis-ubuntu-22-04" ->
            "CIS Ubuntu 22.04 LTS benchmark"

        "branding" ->
            "Web UI customization"

        "centreon" ->
            "Centreon integration"

        "change-validation" ->
            "Change request workflow"

        "consul" ->
            "Hashicorp Consul integration"

        "cve" ->
            "CVE vulnerability assessment"

        "datasources" ->
            "Data synchronization from APIs"

        "dsc" ->
            "Windows support"

        "glpi" ->
            "GLPI integration"

        "multi-tenants" ->
            "Multi-tenants"

        "node-external-reports" ->
            "External reports in node details (HTML/PDF)"

        "notify" ->
            "Non-compliance notifications (Email & Slack)"

        "openscap" ->
            "OpenSCAP integration"

        "scale-out-relay" ->
            "Rudder relays"

        "secret-management" ->
            "Variables with hidden values"

        "security-benchmarks" ->
            "Security benchmarks"

        "system-updates" ->
            "Patch and updates management"

        "vault" ->
            "Vault integration"

        "zabbix" ->
            "Zabbix integration"

        _ ->
            pluginId


findAbiVersionError : List PluginInfoError -> Maybe PluginCalloutError
findAbiVersionError =
    List.Extra.findMap
        (\{ error, message } ->
            if error == "abi.version.error" then
                Just (CalloutWarning message)

            else
                Nothing
        )


{-| The license status the plugin errors tell about, and whether the license is a missing one.
The webapp can disable a plugin for a reason of its own (see `toPlugin`), which is not a license error.
-}
findLicenseStatus : Maybe PluginLicense -> List PluginInfoError -> ( Bool, LicenseStatus )
findLicenseStatus license errors =
    let
        findErr err =
            errors |> List.Extra.find (\{ error } -> error == err)
    in
    case ( license, ( findErr "license.needed.error", findErr "license.expired.error", findErr "license.near.expiration.error" ) ) of
        -- missing license : invalid
        ( _, ( Just { message }, _, _ ) ) ->
            ( True, InvalidLicense message )

        -- expired license : invalid
        ( _, ( _, Just { message }, _ ) ) ->
            ( False, InvalidLicense message )

        ( _, ( Nothing, _, Just { message } ) ) ->
            ( False, NearExpirationLicense message )

        ( Just l, ( Nothing, Nothing, Nothing ) ) ->
            ( False, ValidLicense l )

        ( Nothing, ( Nothing, Nothing, Nothing ) ) ->
            ( False, WithoutLicense )


toLicenseStatusCallout : LicenseStatus -> Maybe PluginCalloutError
toLicenseStatusCallout licenseStatus =
    case licenseStatus of
        InvalidLicense message ->
            Just (CalloutError message)

        NearExpirationLicense message ->
            Just (CalloutWarning message)

        _ ->
            Nothing


toInstallStatus : PluginStatus -> InstallStatus
toInstallStatus p =
    case p of
        StatusEnabled ->
            Installed Enabled

        StatusDisabled ->
            Installed Disabled

        StatusUninstalled ->
            Uninstalled


toPluginLicense : LicenseInfo -> PluginLicense
toPluginLicense { startDate, endDate } =
    { startDate = startDate, endDate = endDate }


{-| We need to infer the plugin ABI version with respects to main version
i.e. minor version without the patch version and without the ~rc1, ~beta2, etc.
-}
docLink : { id : PluginId, abiVersion : String } -> String
docLink { id, abiVersion } =
    let
        rudderVersion =
            abiVersion
                |> String.split "."
                |> List.take 2
                |> String.join "."
    in
    String.join "/" [ "/rudder-doc/reference", rudderVersion, "plugins", id ++ ".html" ]


setInstallStatus : InstallStatus -> Plugin -> Plugin
setInstallStatus status plugin =
    { plugin | installStatus = status }


setPluginType : PluginType -> Plugin -> Plugin
setPluginType pluginType plugin =
    { plugin | pluginType = pluginType }


setLicenseStatus : LicenseStatus -> Plugin -> Plugin
setLicenseStatus license plugin =
    { plugin | licenseStatus = license }


pluginTypeText : PluginType -> String
pluginTypeText arg =
    case arg of
        Webapp ->
            "Webapp"

        Integration ->
            "Integration"


pluginCalloutErrorOrdering : Ordering PluginCalloutError
pluginCalloutErrorOrdering =
    Ordering.byRank
        (\err ->
            case err of
                CalloutError _ ->
                    1

                CalloutWarning _ ->
                    2
        )
        (\_ _ -> Ordering.noConflicts)


pluginCategoryNameText : PluginCategoryName -> String
pluginCategoryNameText category =
    case category of
        PatchManagement ->
            "Patch management"

        SecurityBenchmarks ->
            "Security benchmarks"

        CISBenchmarks ->
            "CIS benchmarks"

        Enterprise ->
            "Enterprise"

        ThirdPartyIntegrations ->
            "Third-party integrations"

        UnknownCategory ->
            "Unknown"
