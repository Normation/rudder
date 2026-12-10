module Onboarding exposing (..)

import Browser
import Browser.Navigation
import Onboarding.DataTypes exposing (Model, Msg(..), Tab(..))
import Onboarding.View exposing (view)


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


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        --todo
        CheckAccessToRepository ->
            ( model, Cmd.none )


init : { contextPath : String } -> ( Model, Cmd Msg )
init flags =
    ( Model flags.contextPath Welcome, Cmd.none )
