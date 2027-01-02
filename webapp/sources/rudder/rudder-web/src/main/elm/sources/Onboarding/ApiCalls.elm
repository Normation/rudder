module Onboarding.ApiCalls exposing (..)

import Http exposing (emptyBody, expectJson, header, jsonBody, request)
import Json.Encode
import Onboarding.DataTypes exposing (AccountSettings, MetricsState, Model, Msg(..))
import Onboarding.JsonDecoder exposing (decodeGetAccountSettings, decodeGetLicenseStatus, decodeGetMetricsSettings, decodeSetupDone)
import Onboarding.JsonEncoder exposing (encodeAccountSettings, encodeMetricsSettings)


getUrl : Model -> String -> String
getUrl m url =
    m.contextPath ++ "/secure/api" ++ url


getAccountSettings : Model -> Cmd Msg
getAccountSettings model =
    request
        { method = "GET"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/plugins/settings"
        , body = emptyBody
        , expect = expectJson GetAccountSettings decodeGetAccountSettings
        , timeout = Nothing
        , tracker = Nothing
        }



{-
   getMetricsSettings : Model -> Cmd Msg
   getMetricsSettings model =
     let
       req =
         request
           { method          = "GET"
           , headers         = []
           , url             = getUrl model "/settings/send_metrics"
           , body            = emptyBody
           , expect          = expectJson decodeGetMetricsSettings
           , timeout         = Nothing
           , withCredentials = False
           }
     in
       send GetMetricsSettings req
-}


postAccountSettings : Model -> AccountSettings -> Cmd Msg
postAccountSettings model accountSettings =
    request
        { method = "POST"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/plugins/settings"
        , body = jsonBody (encodeAccountSettings accountSettings)
        , expect = expectJson PostAccountSettings decodeGetAccountSettings
        , timeout = Nothing
        , tracker = Nothing
        }



{-
   postMetricsSettings : Model -> MetricsState -> Cmd Msg
   postMetricsSettings model metrics =
     let
       req =
         request
           { method          = "POST"
           , headers         = []
           , url             = getUrl model "/settings/send_metrics"
           , body            = jsonBody (encodeMetricsSettings metrics)
           , expect          = expectJson decodeGetMetricsSettings
           , timeout         = Nothing
           , withCredentials = False
           }
     in
       send PostMetricsSettings req
-}


setupDone : Model -> Bool -> Cmd Msg
setupDone model res =
    request
        { method = "POST"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/settings/rudder_setup_done"
        , body = jsonBody (Json.Encode.object [ ( "value", Json.Encode.bool res ) ])
        , expect = expectJson SetupDone decodeSetupDone
        , timeout = Nothing
        , tracker = Nothing
        }


getLicenseStatus : Model -> Cmd Msg
getLicenseStatus model =
    request
        { method = "GET"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/pluginsinternal"
        , body = emptyBody
        , expect = expectJson GetLicenseStatus decodeGetLicenseStatus
        , timeout = Nothing
        , tracker = Nothing
        }
