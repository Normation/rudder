port module Onboarding exposing (update)

import Browser
import Browser.Navigation
import List
import List.Extra
import Maybe.Extra
import Onboarding.ApiCalls exposing (..)
import Onboarding.DataTypes exposing (..)
import Onboarding.Init exposing (init, subscriptions)
import Onboarding.View exposing (view)
import Process
import Result
import Task



--
-- Port for interacting with external JS
--


port successNotification : String -> Cmd msg


port errorNotification : String -> Cmd msg


main =
    Browser.element
        { init = init
        , view = view
        , update = update
        , subscriptions = subscriptions
        }


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        ChangeActiveSection index ->
            let
                activeSection =
                    List.Extra.getAt index model.sections

                newSections =
                    case activeSection of
                        Just s ->
                            case s of
                                Account state settings ->
                                    let
                                        newState =
                                            if state == Default then
                                                Visited

                                            else
                                                state

                                        newSection =
                                            Account newState settings
                                    in
                                    List.Extra.setAt index newSection model.sections

                                {- Metrics state setting  ->
                                   let
                                     newState   = if state == Default then Visited else state
                                     newSection = Metrics newState setting
                                   in
                                     List.Extra.setAt index newSection model.sections
                                -}
                                _ ->
                                    model.sections

                        Nothing ->
                            model.sections
            in
            ( { model | activeSection = index, sections = newSections, animation = False }, Cmd.none )

        GoToLast ->
            ( { model | activeSection = List.length model.sections - 1 }, setupDone model True )

        UpdateSection index newSection ->
            let
                ( newModel, cmd ) =
                    case ( index, model.animation ) of
                        ( 2, False ) ->
                            ( { model | sections = List.Extra.setAt index newSection model.sections, animation = True }, Process.sleep 500 |> Task.perform (always (ChangeActiveSection 3)) )

                        ( 2, True ) ->
                            ( model, Cmd.none )

                        _ ->
                            ( { model | sections = List.Extra.setAt index newSection model.sections }, Cmd.none )
            in
            ( newModel, cmd )

        GetAccountSettings res ->
            case res of
                Ok s ->
                    let
                        newState =
                            if Maybe.Extra.isNothing s.username && Maybe.Extra.isNothing s.password then
                                Default

                            else
                                Completed

                        newSection =
                            Account newState (AccountSettings s.username s.password)

                        newSections =
                            List.Extra.setAt 1 newSection model.sections

                        newModel =
                            { model | sections = newSections }
                    in
                    ( newModel, Cmd.none )

                Err _ ->
                    ( model, errorNotification "Error while fetching account credentials" )

        {-
           GetMetricsSettings res ->
             case res of
               Ok s ->
                 let
                   newState    = case s of
                     NotDefined -> Default
                     _          -> Completed
                   newSection  = Metrics newState s
                   newSections = List.Extra.setAt 2 newSection model.sections
                   newModel    = {model | sections = newSections}
                 in
                   (newModel, Cmd.none)
               Err _ ->
                 (model, (errorNotification "Error while fetching metrics"))
        -}
        SubmitLicenseCredentials ->
            let
                postSettingsCmd =
                    case List.Extra.getAt 1 model.sections of
                        Just s ->
                            case s of
                                Account _ settings ->
                                    Cmd.batch [ postAccountSettings model settings ]

                                _ ->
                                    Cmd.none

                        Nothing ->
                            Cmd.none
            in
            ( model, postSettingsCmd )

        PostAccountSettings (Ok _) ->
            ( model, getLicenseStatus model )

        PostAccountSettings (Err _) ->
            ( model, errorNotification "Error while saving account credentials" )

        {-
           PostMetricsSettings res ->
             let
               flag = case res of
                 Ok _  -> True
                 Err _ -> False
             in
               ({ model | saveMetricsFlag = flag}, setupDone model True)
        -}
        GetLicenseStatus (Ok license) ->
            case license of
                GlobalLicense ->
                    update (ChangeActiveSection (model.activeSection + 1)) model

                NoGlobalLicense ->
                    ( model, errorNotification "Incorrect license credentials" )

        GetLicenseStatus (Err _) ->
            ( model, errorNotification "Error while fetching global license" )

        FinishSetup ->
            ( model, setupDone model True )

        SetupDone (Ok _) ->
            ( model
            , Cmd.batch
                [ successNotification "Your changes have been saved. Redirecting to dashboard in a few seconds ..."
                , Task.perform (always Redirect) (Process.sleep 3000)
                ]
            )

        SetupDone (Err _) ->
            ( model, errorNotification "Error while setting rudder_setup_done setting" )

        Redirect ->
            ( model, Browser.Navigation.load (model.contextPath ++ "/secure/index.html") )
