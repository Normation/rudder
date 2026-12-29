port module Onboarding exposing (..)

import Browser
import Dict
import Http exposing (Error(..))
import Onboarding.ApiCalls exposing (getPluginInfos, getSetupDone, postAccountSettings, postSetupDone)
import Onboarding.DataTypes exposing (AccountForm(..), AccountSettings, ContextPath(..), LicenseInfo(..), Model, Msg(..), PluginWithLicense, PluginsWithLicense(..), Tab(..))
import Onboarding.View exposing (view)
import Plugins.PluginData exposing (LicenseGlobal, LicenseStatus(..), Plugin)
import String.Extra
import Time
import TimeZone


port errorNotification : String -> Cmd msg


main =
    Browser.element
        { init = init
        , view = view
        , update = update
        , subscriptions = subscriptions
        }


subscriptions : Model -> Sub Msg
subscriptions model =
    Sub.none


noGlobalLicense : LicenseGlobal
noGlobalLicense =
    { licensees = Nothing
    , startDate = Nothing
    , endDates = Nothing
    , maxNodes = Nothing
    }


pluginsRequiringLicense : List Plugin -> List PluginWithLicense
pluginsRequiringLicense fullPluginsList =
    fullPluginsList
        |> List.filterMap
            (\p ->
                case p.licenseStatus of
                    ValidLicense license ->
                        Just { plugin = p, licenseInfo = PluginLicense license }

                    NearExpirationLicense msg ->
                        Just { plugin = p, licenseInfo = NearExpiration msg }

                    _ ->
                        Nothing
            )


formToAccountSettings : AccountForm -> AccountSettings
formToAccountSettings accountForm =
    case accountForm of
        AccountFormEmpty ->
            { username = "", password = "" }

        AccountFormInvalid accountSettings ->
            accountSettings

        AccountFormValid accountSettings ->
            accountSettings

        AccountFormSaving accountSettings ->
            accountSettings


accountSettingsToForm : AccountSettings -> AccountForm
accountSettingsToForm ({ username, password } as settings) =
    if String.Extra.isBlank username || String.Extra.isBlank password then
        AccountFormInvalid settings

    else
        AccountFormValid settings


updateAccountFormUsername : String -> AccountForm -> AccountForm
updateAccountFormUsername username accountForm =
    accountForm
        |> formToAccountSettings
        |> (\s -> { s | username = username })
        |> accountSettingsToForm


updateAccountFormPassword : String -> AccountForm -> AccountForm
updateAccountFormPassword password accountForm =
    accountForm
        |> formToAccountSettings
        |> (\s -> { s | password = password })
        |> accountSettingsToForm


undoSavingFormState : Model -> Model
undoSavingFormState model =
    case model.currentTab of
        ConfigureLicense accountForm ->
            let
                form =
                    accountForm |> formToAccountSettings |> accountSettingsToForm
            in
            { model | currentTab = ConfigureLicense form }

        _ ->
            model


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        ApiCall cmd ->
            ( model, cmd )

        GetSetupDone res ->
            case res of
                Ok True ->
                    ( model, getPluginInfos model.contextPath GetPluginsInit )

                Ok False ->
                    ( { model | currentTab = Welcome }, Cmd.none )

                Err err ->
                    { model | currentTab = Welcome } |> processApiError "fetching value of rudder_setup_done setting" err

        GetPluginsInit (Ok pluginsWithLicense) ->
            case pluginsWithLicense of
                NoGlobalLicense ->
                    ( { model | currentTab = NoLicense }, Cmd.none )

                PluginList licenseGlobal plugins ->
                    ( { model | currentTab = Success licenseGlobal (plugins |> pluginsRequiringLicense) }, Cmd.none )

        GetPluginsInit (Err err) ->
            { model | currentTab = Welcome } |> processApiError "fetching license and plugin settings" err

        SkipLicenseConfiguration ->
            ( model, postSetupDone model.contextPath SetupDoneNoLicense )

        SetupDoneNoLicense (Ok _) ->
            ( { model | currentTab = NoLicense }, Cmd.none )

        SetupDoneNoLicense (Err err) ->
            processApiError "updating rudder_setup_done setting" err model

        ChooseOnlineConfiguration ->
            ( { model | currentTab = ConfigureLicense AccountFormEmpty }, Cmd.none )

        UpdateAccountSettingsLicenseId username ->
            case model.currentTab of
                ConfigureLicense accountForm ->
                    ( { model | currentTab = ConfigureLicense (accountForm |> updateAccountFormUsername username) }, Cmd.none )

                _ ->
                    ( model, Cmd.none )

        UpdateAccountSettingsPassword password ->
            case model.currentTab of
                ConfigureLicense accountForm ->
                    ( { model | currentTab = ConfigureLicense (accountForm |> updateAccountFormPassword password) }, Cmd.none )

                _ ->
                    ( model, Cmd.none )

        SubmitLicenseCredentials ->
            case model.currentTab of
                ConfigureLicense accountForm ->
                    case accountForm of
                        AccountFormValid accountSettings ->
                            let
                                tab =
                                    ConfigureLicense <| AccountFormSaving accountSettings
                            in
                            ( { model | currentTab = tab }, postAccountSettings model.contextPath accountSettings )

                        _ ->
                            ( model, Cmd.none )

                _ ->
                    ( model, Cmd.none )

        PostAccountSettings (Ok _) ->
            ( model, getPluginInfos model.contextPath GetPlugins )

        PostAccountSettings (Err err) ->
            model |> undoSavingFormState |> processApiError "posting account settings" err

        GetPlugins (Ok pluginsWithLicense) ->
            case pluginsWithLicense of
                NoGlobalLicense ->
                    ( model, errorNotification "Incorrect license credentials" )

                PluginList licenseGlobal plugins ->
                    ( { model | currentTab = Success licenseGlobal (plugins |> pluginsRequiringLicense) }, Cmd.none )

        GetPlugins (Err err) ->
            model |> undoSavingFormState |> processApiError "fetching license and plugin settings" err


processApiError : String -> Error -> Model -> ( Model, Cmd Msg )
processApiError apiName err model =
    let
        message =
            case err of
                BadUrl url ->
                    "The URL " ++ url ++ " was invalid"

                Timeout ->
                    "Unable to reach the server, try again"

                NetworkError ->
                    "Unable to reach the server, check your network connection"

                BadStatus 500 ->
                    "The server had a problem, try again later"

                BadStatus 400 ->
                    "Verify your information and try again"

                BadStatus _ ->
                    "Unknown error"

                BadBody errorMessage ->
                    errorMessage
    in
    ( model, errorNotification ("Error when " ++ apiName ++ ", details: \n" ++ message) )


init : { contextPath : String, timeZone : String } -> ( Model, Cmd Msg )
init flags =
    let
        initTimeZone =
            Dict.get flags.timeZone TimeZone.zones
                |> Maybe.withDefault (\() -> Time.utc)

        model =
            Model (ContextPath flags.contextPath) Loading (initTimeZone ())
    in
    ( model, getSetupDone model.contextPath )
