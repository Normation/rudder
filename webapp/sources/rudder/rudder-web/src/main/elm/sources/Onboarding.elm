port module Onboarding exposing (..)

import Browser
import Http exposing (Error(..))
import Onboarding.ApiCalls exposing (getPluginInfos, getSetupDone, postAccountSettings, postSetupDone)
import Onboarding.DataTypes exposing (AccountSettings, Model, Msg(..), Tab(..))
import Onboarding.PluginData exposing (LicenseGlobal)
import Onboarding.View exposing (view)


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


emptyLicenseCredentials : AccountSettings -> Bool
emptyLicenseCredentials { username, password } =
    ((username == Nothing) || (username == Just "")) && ((password == Nothing) || (password == Just ""))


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

        GetPluginsInit (Ok pluginMetadata) ->
            case pluginMetadata.license of
                Nothing ->
                    ( { model | currentTab = NoLicense }, Cmd.none )

                Just license ->
                    if license == noGlobalLicense then
                        ( { model | currentTab = NoLicense }, Cmd.none )

                    else
                        ( { model | currentTab = Success license pluginMetadata.plugins }, Cmd.none )

        GetPluginsInit (Err _) ->
            ( { model | currentTab = Welcome }, Cmd.none )

        SkipLicenseConfiguration ->
            ( model, postSetupDone model SetupDoneNoLicense )

        SetupDoneNoLicense (Ok _) ->
            ( { model | currentTab = NoLicense }, Cmd.none )

        SetupDoneNoLicense (Err err) ->
            processApiError "updating rudder_setup_done setting" err model

        ChooseOnlineConfiguration ->
            {- fixme
               make getRepository api call work so that we can test connection to repository with
               (model, (getRepository model |> ApiCall)) instead of going directly to the ConfigureLicense screen
            -}
            ( { model | currentTab = ConfigureLicense (AccountSettings Nothing Nothing) }, Cmd.none )

        CheckAccessToRepository (Ok _) ->
            ( { model | currentTab = ConfigureLicense (AccountSettings Nothing Nothing) }, Cmd.none )

        CheckAccessToRepository (Err err) ->
            processApiError "checking access to repository.rudder.io" err model

        UpdateAccountSettingsLicenseId username ->
            case model.currentTab of
                ConfigureLicense accountSettings ->
                    ( { model | currentTab = ConfigureLicense { accountSettings | username = Just username } }, Cmd.none )

                _ ->
                    ( model, Cmd.none )

        UpdateAccountSettingsPassword password ->
            case model.currentTab of
                ConfigureLicense accountSettings ->
                    ( { model | currentTab = ConfigureLicense { accountSettings | password = Just password } }, Cmd.none )

                _ ->
                    ( model, Cmd.none )

        SubmitLicenseCredentials ->
            case model.currentTab of
                ConfigureLicense accountSettings ->
                    if accountSettings |> emptyLicenseCredentials then
                        --fixme error section under the form instead of an error notification?
                        ( model, errorNotification "License credentials cannot be empty" )

                    else
                        ( model, postAccountSettings model accountSettings )

                _ ->
                    ( model, Cmd.none )

        PostAccountSettings (Ok _) ->
            ( model, getPluginInfos model GetPlugins )

        PostAccountSettings (Err err) ->
            processApiError "posting account settings" err model

        GetPlugins (Ok pluginMetadata) ->
            case pluginMetadata.license of
                Nothing ->
                    --todo add more details in the error?
                    ( model, errorNotification "Incorrect license credentials" )

                Just license ->
                    if license == noGlobalLicense then
                        --todo add more details in the error?
                        ( model, errorNotification "Incorrect license credentials" )

                    else
                        ( { model | currentTab = Success license pluginMetadata.plugins }, Cmd.none )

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


init : { contextPath : String } -> ( Model, Cmd Msg )
init flags =
    let
        model =
            Model flags.contextPath Loading
    in
    ( model, getSetupDone model )
