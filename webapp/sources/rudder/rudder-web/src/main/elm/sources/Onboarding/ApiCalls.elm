module Onboarding.ApiCalls exposing (..)

import Http exposing (emptyBody, expectJson, expectString, header, jsonBody, request)
import Json.Encode
import Onboarding.DataTypes exposing (AccountSettings, Model, Msg(..))
import Onboarding.JsonDecoder exposing (decodeGetAccountSettings, decodeGetPluginMetadata, decodeSetupDone)
import Onboarding.JsonEncoder exposing (encodeAccountSettings)


getUrl : Model -> String -> String
getUrl m url =
    m.contextPath ++ "/secure/api" ++ url


getRepository : Model -> Cmd Msg
getRepository model =
    Http.get
        { url = "repository.rudder.io"
        , expect = expectString CheckAccessToRepository
        }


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


getPluginInfos : Model -> Cmd Msg
getPluginInfos model =
    request
        { method = "GET"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/pluginsinternal"
        , body = emptyBody
        , expect = expectJson ApiGetPlugins decodeGetPluginMetadata
        , timeout = Nothing
        , tracker = Nothing
        }


setupDone : Model -> (Result Http.Error Bool -> Msg) -> Cmd Msg
setupDone model setupDoneMsg =
    request
        { method = "POST"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/settings/rudder_setup_done"
        , body = jsonBody (Json.Encode.object [ ( "value", Json.Encode.bool True ) ])
        , expect = expectJson setupDoneMsg decodeSetupDone
        , timeout = Nothing
        , tracker = Nothing
        }
