module Onboarding.View exposing (view)

import Html exposing (Html, a, br, button, div, h3, i, input, label, li, span, text, ul)
import Html.Attributes exposing (class, href, name, type_)
import Html.Events exposing (onClick, onInput)
import Onboarding.ApiCalls exposing (getRepository)
import Onboarding.DataTypes exposing (Model, Msg(..), Tab(..))
import Onboarding.PluginData exposing (LicenseGlobal, Plugin, PluginMetadata)


view : Model -> Html Msg
view model =
    {-
       div []
           [ viewWelcome, viewConfigureLicense, viewSkipLicenseConfiguration model, viewOffline ]
    -}
    case model.currentTab of
        Welcome ->
            viewWelcome

        ConfigureLicense _ ->
            viewConfigureLicense

        NoLicense ->
            viewSkipLicenseConfiguration model

        Offline ->
            viewOffline

        Success license plugins ->
            viewSuccess model license plugins


viewWelcome : Html Msg
viewWelcome =
    div
        []
        [ h3 [] [ text "Welcome!" ]
        , br [] []
        , div [] [ text "The installation of Rudder is complete." ]
        , br [] []
        , div [] [ text "Some Rudder plugins are only available with a Rudder license;" ]
        , div [] [ text "if you have a license, configure it now in order to access the plugins included therein." ]
        , div [] [ text "If you do not have a license, this step can be skipped altogether." ]
        , br [] []
        , button [ class "btn btn-success me-2", onClick ChooseOnlineConfiguration ] [ text "I have a license" ]
        , skipLicenseConfigurationButton "Skip license configuration"
        ]


viewConfigureLicense : Html Msg
viewConfigureLicense =
    div
        []
        [ h3 [] [ text "License configuration" ]
        , div []
            [ div [ class "form-group" ]
                [ label []
                    [ text "License Id"
                    , input
                        [ class "form-control sm-width"
                        , type_ "text"
                        , name "rudder-username"
                        , onInput UpdateAccountSettingsLicenseId
                        ]
                        []
                    ]
                ]
            , div [ class "form-group" ]
                [ label []
                    [ text "Password"
                    , input
                        [ class "form-control sm-width"
                        , type_ "password"
                        , name "rudder-password"
                        , onInput UpdateAccountSettingsPassword
                        ]
                        []
                    ]
                ]
            ]
        , div [ class "wizard-btn-group sm-width" ]
            [ div [] [ button [ class "btn btn-success mb-2", onClick SubmitLicenseCredentials ] [ text "Configure license" ] ]
            , skipLicenseConfigurationButton "Skip license configuration"
            ]
        ]


viewSkipLicenseConfiguration : Model -> Html Msg
viewSkipLicenseConfiguration model =
    div
        []
        [ h3 [] [ text "License configuration skipped" ]
        , ul [ class "sections-summary" ]
            [ li [ class "section-default" ]
                [ div []
                    [ i [ class "fa fa-info-circle" ] []
                    , text "No license was configured."
                    ]
                ]
            , div []
                [ text "If you wish to configure a license in the future, you can do so in the "
                , a [ href (model.contextPath ++ "/secure/administration/pluginInformation") ] [ text "Plugins & license" ]
                , text " page."
                ]
            , div []
                [ span [] [ text "If you are new to Rudder, we advise that you follow the " ]
                , a [ href "/rudder-doc/get-started/current/index.html" ] [ text "getting started" ]
                , span [] [ text " guide." ]
                ]
            ]
        , goToDashboardButton model "Close"
        ]


viewOffline : Html Msg
viewOffline =
    div
        []
        [ h3 [] [ text "Offline license configuration" ]
        , br [] []
        , div [] [ text "Your browser seems unable to reach the Rudder repository server." ]
        , div []
            [ text "In order to download and use plugins while offline, please follow "
            , a [ href "/reference/9.2/plugins/index.html#_manual_or_offline_plugins_installation" ] [ text "this documentation." ]
            ]
        , br [] []
        , skipLicenseConfigurationButton "Close"
        ]


viewSuccess : Model -> LicenseGlobal -> List Plugin -> Html Msg
viewSuccess model license pluginList =
    div
        []
        [ h3 [] [ text "Success" ]
        , ul [ class "sections-summary" ]
            [ li [ class "section-complete" ]
                [ div []
                    [ i [ class "fa fa-check" ] []
                    , text "Your license was configured successfully."
                    ]
                ]
            , div [] [ text ("Your license allows for a maximum number of " ++ "20" ++ " nodes,") ] --todo
            , div [] [ text "as well as access to the following plugins:" ]
            , li [] [ text "Todo plugins table here" ] --todo
            , div []
                [ span [] [ text "You can go to the " ]
                , a [ href (model.contextPath ++ "/secure/administration/pluginInformation") ] [ text "Plugins & license" ]
                , span [] [ text " page to download all available plugins and start using them right away." ]
                ]
            , div []
                [ span [] [ text "If you are new to Rudder, we advise that you follow the " ]
                , a [ href "/rudder-doc/get-started/current/index.html" ] [ text "getting started" ]
                , span [] [ text " guide." ]
                ]
            ]
        , goToDashboardButton model "Close"
        ]


skipLicenseConfigurationButton : String -> Html Msg
skipLicenseConfigurationButton btnLabel =
    button [ onClick SkipLicenseConfiguration, class "btn btn-default" ] [ text btnLabel ]


goToDashboardButton : { a | contextPath : String } -> String -> Html Msg
goToDashboardButton model btnLabel =
    a [ href (model.contextPath ++ "/secure/index.html"), class "btn btn-default" ] [ text btnLabel ]
