module Onboarding.View exposing (view)

import Html exposing (Html, a, br, button, div, em, h3, i, input, label, li, span, table, tbody, td, text, th, thead, tr, ul)
import Html.Attributes exposing (attribute, class, href, name, type_)
import Html.Events exposing (onClick, onInput)
import Onboarding.DataTypes exposing (Model, Msg(..), Tab(..))
import Onboarding.PluginData exposing (LicenseGlobal, LicenseStatus(..), Plugin, PluginMetadata)


view : Model -> Html Msg
view model =
    case model.currentTab of
        Loading ->
            text ""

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
        , div [] [ text "Please enter your license id and password." ]
        , div [] [ text "Your license id should have been sent to you by e-mail, and you need to have already chosen a password." ]
        , br [] []
        , div []
            [ div [ class "form-group" ]
                [ label []
                    [ text "License Id"
                    , input
                        [ class "form-control sm-width"
                        , type_ "text"
                        , name "rudder-username"
                        , attribute "aria-label" "license id"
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
                        , attribute "aria-label" "license password"
                        , onInput UpdateAccountSettingsPassword
                        ]
                        []
                    ]
                ]
            ]
        , div []
            [ button [ class "btn btn-success mb-2", onClick SubmitLicenseCredentials ] [ text "Configure license" ]
            , br [] []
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
            , div [] [ text ("Your license allows for " ++ displayMaxNumberOfNodes license ++ ",") ]
            , div [] [ text "as well as access to the following plugins:" ]

            {- fixme
               eventually, when plugin category is included in result of GET /pluginsinternal,
               display plugins organized by category
            -}
            , pluginsTableUncategorized pluginList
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


displayMaxNumberOfNodes : LicenseGlobal -> String
displayMaxNumberOfNodes license =
    case license.maxNodes of
        Just maxNodes ->
            "a maximum number of " ++ String.fromInt maxNodes ++ " nodes"

        Nothing ->
            "an unlimited number of nodes"


pluginsTableUncategorized : List Plugin -> Html Msg
pluginsTableUncategorized pluginList =
    let
        pluginListElement : Plugin -> Html Msg
        pluginListElement plugin =
            li
                [ class "list-group-item" ]
                [ text plugin.description
                , text " "
                , em [] [ text <| "(" ++ plugin.id ++ ")" ]
                ]
    in
    li []
        [ div [ class "col-sm-6 mt-2 me-2" ]
            [ ul [ class "list-group" ]
                (pluginList
                    |> List.filter
                        (\p ->
                            case p.licenseStatus of
                                ValidLicense _ ->
                                    True

                                NearExpirationLicense _ ->
                                    True

                                _ ->
                                    False
                        )
                    |> List.map pluginListElement
                )
            ]
        ]


skipLicenseConfigurationButton : String -> Html Msg
skipLicenseConfigurationButton btnLabel =
    button [ onClick SkipLicenseConfiguration, class "btn btn-default" ] [ text btnLabel ]


goToDashboardButton : { a | contextPath : String } -> String -> Html Msg
goToDashboardButton model btnLabel =
    a [ href (model.contextPath ++ "/secure/index.html"), class "btn btn-default" ] [ text btnLabel ]
