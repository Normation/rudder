port module Onboarding exposing (..)

import Browser
import Dict
import Http exposing (Error(..))
import Onboarding.ApiCalls exposing (getPluginInfos, postAccountSettings, postSetupDone)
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


validateAccountForm : (AccountSettings -> AccountSettings) -> Bool -> AccountForm -> AccountForm
validateAccountForm updateAccountSettings undoSavingState accountForm =
    let
        validAccountSettings settings =
            not (String.Extra.isBlank settings.username) && not (String.Extra.isBlank settings.password)

        applySettingsToForm settings =
            (if validAccountSettings settings then
                AccountFormValid

             else
                AccountFormInvalid
            )
                settings
    in
    case accountForm of
        AccountFormEmpty ->
            updateAccountSettings { username = "", password = "" } |> applySettingsToForm

        AccountFormInvalid accountSettings ->
            updateAccountSettings accountSettings |> applySettingsToForm

        AccountFormValid accountSettings ->
            updateAccountSettings accountSettings |> applySettingsToForm

        AccountFormSaving accountSettings ->
            let
                updatedSettings =
                    updateAccountSettings accountSettings
            in
            if undoSavingState then
                updatedSettings |> applySettingsToForm

            else
                AccountFormSaving updatedSettings


updateAccountFormUsername : String -> AccountForm -> AccountForm
updateAccountFormUsername username =
    validateAccountForm (\settings -> { settings | username = username }) False


updateAccountFormPassword : String -> AccountForm -> AccountForm
updateAccountFormPassword password =
    validateAccountForm (\settings -> { settings | password = password }) False


undoSavingFormState : Model -> Model
undoSavingFormState model =
    case model.currentTab of
        ConfigureLicense accountForm ->
            let
                form =
                    validateAccountForm identity True accountForm
            in
            { model | currentTab = ConfigureLicense form }

        _ ->
            model


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        ApiCall cmd ->
            ( model, cmd )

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

                PluginList plugins ->
                    ( { model | currentTab = Success (plugins |> pluginsRequiringLicense) }, Cmd.none )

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
            Model (ContextPath flags.contextPath) Welcome (initTimeZone ())
    in
    ( model, Cmd.none )
