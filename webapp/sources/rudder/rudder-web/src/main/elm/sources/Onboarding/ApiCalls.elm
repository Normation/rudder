module Onboarding.ApiCalls exposing (..)

import Http exposing (emptyBody, request)
import Onboarding.DataTypes exposing (Model, Msg)


accessRepository : Model -> Cmd Msg
accessRepository model =
    request
        { method = "GET"
        , headers = Debug.todo ""
        , url = Debug.todo ""
        , body = emptyBody
        , expect = Debug.todo ""
        , timeout = Nothing
        , tracker = Nothing
        }
