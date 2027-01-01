module Onboarding.ApiCalls exposing (..)

import Http exposing (emptyBody, expectJson, header, jsonBody, request)
import Json.Encode
import Onboarding.DataTypes exposing (AccountSettings, ContextPath(..), Model, Msg(..), PluginsWithLicense)
import Onboarding.JsonDecoder exposing (decodeGetAccountSettings, decodeGetPluginsWithLicense, decodeSetupDone)
import Onboarding.JsonEncoder exposing (encodeAccountSettings)


getUrl : ContextPath -> String -> String
getUrl (ContextPath cp) url =
    cp ++ "/secure/api" ++ url


postAccountSettings : ContextPath -> AccountSettings -> Cmd Msg
postAccountSettings contextPath accountSettings =
    request
        { method = "POST"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl contextPath "/plugins/settings"
        , body = jsonBody (encodeAccountSettings accountSettings)
        , expect = expectJson PostAccountSettings decodeGetAccountSettings
        , timeout = Nothing
        , tracker = Nothing
        }


getPluginInfos : ContextPath -> (Result Http.Error PluginsWithLicense -> Msg) -> Cmd Msg
getPluginInfos contextPath getPluginsMsg =
    request
        { method = "GET"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl contextPath "/pluginsinternal"
        , body = emptyBody
        , expect = expectJson getPluginsMsg decodeGetPluginsWithLicense
        , timeout = Nothing
        , tracker = Nothing
        }


postSetupDone : ContextPath -> (Result Http.Error Bool -> Msg) -> Cmd Msg
postSetupDone contextPath setupDoneMsg =
    request
        { method = "POST"
        , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
        , url = getUrl contextPath "/settings/rudder_setup_done"
        , body = jsonBody (Json.Encode.object [ ( "value", Json.Encode.bool True ) ])
        , expect = expectJson setupDoneMsg decodeSetupDone
        , timeout = Nothing
        , tracker = Nothing
        }
