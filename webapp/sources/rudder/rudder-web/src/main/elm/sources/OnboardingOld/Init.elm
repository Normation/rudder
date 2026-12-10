module OnboardingOld.Init exposing (..)

import List exposing (..)
import OnboardingOld.ApiCalls exposing (getAccountSettings)
import OnboardingOld.DataTypes exposing (..)


subscriptions : Model -> Sub Msg
subscriptions model =
    Sub.none


init : { contextPath : String } -> ( Model, Cmd Msg )
init flags =
    let
        sections : List Section
        sections =
            [ Welcome
            , Account Default (AccountSettings Nothing Nothing)

            -- Metrics are not available for now so we remove the section see https://issues.rudder.io/issues/20394
            --, Metrics Default NotDefined
            , GettingStarted Default
            ]

        initModel =
            Model flags.contextPath sections 0 False True True
    in
    ( initModel
    , getAccountSettings initModel
    )
