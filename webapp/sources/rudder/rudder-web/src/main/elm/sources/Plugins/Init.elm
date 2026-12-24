module Plugins.Init exposing (..)

import Dict
import Plugins.Action exposing (initPluginsAction)
import Plugins.ApiCalls exposing (getPluginInfos)
import Plugins.DataTypes exposing (..)
import Plugins.Select exposing (noSelected)
import Task
import Time exposing (millisToPosix)
import TimeZone


subscriptions : Model -> Sub Msg
subscriptions model =
    Sub.none


init : { contextPath : String, timeZone : String } -> ( Model, Cmd Msg )
init flags =
    let
        initTimeZone =
            Dict.get flags.timeZone TimeZone.zones
                |> Maybe.withDefault (\() -> Time.utc)

        initUI : UI
        initUI =
            { loading = True, view = { viewModel = initPluginsViewModel, error = Nothing, modalState = NoModal }, sidePaneView = SidePaneEmpty }

        initModel : Model
        initModel =
            { contextPath = flags.contextPath
            , license = Nothing
            , now = millisToPosix 0
            , zone = initTimeZone ()
            , plugins = Dict.empty
            , ui = initUI
            }
    in
    ( initModel
    , Cmd.batch [ getInitTime, getPluginInfos initModel ]
    )


getInitTime : Cmd Msg
getInitTime =
    Time.now |> Task.perform Now


initPluginsViewModel : PluginsViewModel
initPluginsViewModel =
    { plugins = Dict.empty
    , selected = noSelected
    , filters = initFilters
    , installAction = initPluginsAction
    , enableAction = initPluginsAction
    , disableAction = initPluginsAction
    , uninstallAction = initPluginsAction
    }
