module Onboarding.JsonEncoder exposing (encodeAccountSettings)

import Json.Encode exposing (Value, object, string)
import Json.Encode.Extra exposing (maybe)
import Onboarding.DataTypes exposing (AccountSettings)


encodeAccountSettings : AccountSettings -> Value
encodeAccountSettings accountSettings =
    let
        data =
            object
                [ ( "username", string accountSettings.username )
                , ( "password", string accountSettings.password )
                ]
    in
    data
