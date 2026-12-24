module Onboarding.ApiCalls exposing (..)

import Http exposing (emptyBody, expectJson, expectString, header, jsonBody, request)
import Json.Encode
import Onboarding.DataTypes exposing (AccountSettings, Model, Msg(..))
import Onboarding.JsonDecoder exposing (decodeGetAccountSettings, decodeGetPluginMetadata, decodeSetupDone)
import Onboarding.JsonEncoder exposing (encodeAccountSettings)
import Onboarding.PluginData exposing (PluginMetadata)


getUrl : Model -> String -> String
getUrl m url =
    m.contextPath ++ "/secure/api" ++ url


getRepository : Model -> Cmd Msg
getRepository model =
    Http.get
        { url = "repository.rudder.io"
        , expect = expectString CheckAccessToRepository
        }


getSetupDone : Model -> Cmd Msg
getSetupDone model =
    request
        { method = "GET"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/settings/rudder_setup_done"
        , body = emptyBody
        , expect = expectJson GetSetupDone decodeSetupDone
        , timeout = Nothing
        , tracker = Nothing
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


getPluginInfos : Model -> (Result Http.Error PluginMetadata -> Msg) -> Cmd Msg
getPluginInfos model getPluginsMsg =
    request
        { method = "GET"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/pluginsinternal"
        , body = emptyBody
        , expect = expectJson getPluginsMsg decodeGetPluginMetadata
        , timeout = Nothing
        , tracker = Nothing
        }


postSetupDone : Model -> (Result Http.Error Bool -> Msg) -> Cmd Msg
postSetupDone model setupDoneMsg =
    request
        { method = "POST"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl model "/settings/rudder_setup_done"
        , body = jsonBody (Json.Encode.object [ ( "value", Json.Encode.bool True ) ])
        , expect = expectJson setupDoneMsg decodeSetupDone
        , timeout = Nothing
        , tracker = Nothing
        }
