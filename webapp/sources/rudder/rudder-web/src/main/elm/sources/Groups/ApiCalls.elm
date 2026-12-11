module Groups.ApiCalls exposing (..)

import GroupRelatedRules.DataTypes exposing (GroupId)
import Groups.DataTypes exposing (..)
import Groups.JsonDecoder exposing (..)
import Http exposing (emptyBody, expectJson, header, request)
import Url.Builder exposing (QueryParameter, string)



--
-- This files contains all API calls for the Group compliance UI
--


getUrl : Model -> List String -> List QueryParameter -> String
getUrl m url p =
    Url.Builder.relative (m.contextPath :: "secure" :: "api" :: url) p


getGroupsCompliance : TargetFilterAll -> Model -> Cmd Msg
getGroupsCompliance targetFilter model =
    let
        req =
            request
                { method = "GET"
                , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
                , url = getUrl model [ "compliance", "summary", "groups" ] [ string "targets" (targetFilterString targetFilter) ]
                , body = emptyBody
                , expect = expectJson GetGroupsComplianceResult decodeGetGroupsCompliance
                , timeout = Nothing
                , tracker = Nothing
                }
    in
    req


getGroupsTree : Model -> Bool -> Cmd Msg
getGroupsTree model chainInitTable =
    let
        req =
            request
                { method = "GET"
                , headers = [ header "X-Requested-With" "XMLHttpRequest" ]
                , url = getUrl model [ "groupsinternal", "categorytree" ] []
                , body = emptyBody
                , expect = expectJson (\r -> GetGroupsTreeResult r chainInitTable) decodeGetGroupsTree
                , timeout = Nothing
                , tracker = Nothing
                }
    in
    req
