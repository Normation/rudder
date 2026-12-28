port module Onboarding exposing (..)

import Browser
import Dict
import Http exposing (Error(..))
import Onboarding.ApiCalls exposing (getPluginInfos, getSetupDone, postAccountSettings, postSetupDone)
import Onboarding.DataTypes exposing (AccountForm(..), AccountSettings, LicenseInfo(..), Model, Msg(..), PluginWithLicense, PluginsWithLicense(..), Tab(..))
import Onboarding.View exposing (view)
import Plugins.PluginData exposing (LicenseGlobal, LicenseStatus(..), Plugin)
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


updateAccountFormUsername : String -> AccountForm -> AccountForm
updateAccountFormUsername username accountForm =
    case accountForm of
        AccountFormEmpty ->
            if username == "" then
                AccountFormEmpty

            else
                AccountFormValid { username = username, password = "" }

        AccountFormValid accountSettings ->
            AccountFormValid { accountSettings | username = username }


updateAccountFormPassword : String -> AccountForm -> AccountForm
updateAccountFormPassword password accountForm =
    case accountForm of
        AccountFormEmpty ->
            if password == "" then
                AccountFormEmpty

            else
                AccountFormValid { username = "", password = password }

        AccountFormValid accountSettings ->
            AccountFormValid { accountSettings | password = password }


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        ApiCall cmd ->
            ( model, cmd )

        GetSetupDone res ->
            case res of
                Ok True ->
                    ( model, getPluginInfos model GetPluginsInit )

                _ ->
                    ( { model | currentTab = Welcome }, Cmd.none )

        GetPluginsInit (Ok pluginsWithLicense) ->
            case pluginsWithLicense of
                NoGlobalLicense ->
                    ( { model | currentTab = NoLicense }, Cmd.none )

                PluginList licenseGlobal plugins ->
                    ( { model | currentTab = Success licenseGlobal (plugins |> pluginsRequiringLicense) }, Cmd.none )

        GetPluginsInit (Err _) ->
            ( { model | currentTab = Welcome }, Cmd.none )

        SkipLicenseConfiguration ->
            ( model, postSetupDone model SetupDoneNoLicense )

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
                        AccountFormEmpty ->
                            ( model, Cmd.none )

                        AccountFormValid accountSettings ->
                            ( model, postAccountSettings model accountSettings )

                _ ->
                    ( model, Cmd.none )

        PostAccountSettings (Ok _) ->
            ( model, getPluginInfos model GetPlugins )

        PostAccountSettings (Err err) ->
            processApiError "posting account settings" err model

        GetPlugins (Ok pluginsWithLicense) ->
            case pluginsWithLicense of
                NoGlobalLicense ->
                    ( model, errorNotification "Incorrect license credentials" )

                PluginList licenseGlobal plugins ->
                    ( { model | currentTab = Success licenseGlobal (plugins |> pluginsRequiringLicense) }, Cmd.none )

        GetPlugins (Err err) ->
            processApiError "fetching license and plugin settings" err model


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
            Model flags.contextPath Loading (initTimeZone ())
    in
    ( model, getSetupDone model )
