module Onboarding.View exposing (view)

import Html exposing (Html, a, br, button, div, em, h3, i, input, label, li, p, span, strong, table, tbody, td, text, th, thead, tr, ul)
import Html.Attributes exposing (attribute, class, disabled, href, name, style, type_)
import Html.Events exposing (onClick, onInput)
import Onboarding.DataTypes exposing (AccountForm(..), LicenseInfo(..), Model, Msg(..), PluginWithLicense, Tab(..))
import Plugins.PluginData exposing (LicenseGlobal, LicenseStatus(..), Plugin, PluginMetadata)
import Time exposing (Zone)
import Utils.DateUtils exposing (posixToDateString)


view : Model -> Html Msg
view model =
    case model.currentTab of
        Loading ->
            div
                [ class "spinner-border", Html.Attributes.attribute "role" "status" ]
                [ span [ class "sr-only", style "display" "none" ] [ text "Loading..." ]
                ]

        Welcome ->
            viewWelcome

        ConfigureLicense accountForm ->
            viewConfigureLicense accountForm

        NoLicense ->
            viewSkipLicenseConfiguration model

        Success license plugins ->
            -- viewSuccess model license plugins
            viewConfigureLicense AccountFormEmpty


viewWelcome : Html Msg
viewWelcome =
    div
        []
        [ h3 [] [ text "Welcome!" ]
        , p [] [ text "The installation of Rudder is complete." ]
        , ul []
            [ text "Some Rudder plugins are only available with a "
            , strong [] [ text "Rudder license" ]
            , text ";"
            , li [] [ text "if you have a license, configure it now in order to access the plugins included therein." ]
            , li [] [ text "If not, this step can be skipped altogether." ]
            ]
        , button [ class "btn btn-success me-2", onClick ChooseOnlineConfiguration ] [ text "I have a license" ]
        , skipLicenseConfigurationButton "Skip license configuration"
        ]


viewConfigureLicense : AccountForm -> Html Msg
viewConfigureLicense accountForm =
    div
        []
        [ h3 [] [ text "License configuration" ]
        , ul []
            [ li [] [ text "Please enter your license id and password." ]
            , li [] [ em [] [ text "Your license id should have been sent to you by e-mail, and you need to have already chosen a password." ] ]
            ]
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
            [ button
                [ class "btn btn-success mb-2"
                , onClick SubmitLicenseCredentials
                , disabled (accountForm == AccountFormEmpty)
                ]
                [ text "Configure license" ]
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


viewSuccess : Model -> LicenseGlobal -> List PluginWithLicense -> Html Msg
viewSuccess model license pluginList =
    let
        licensees =
            license.licensees |> Maybe.map (String.join ", ") |> Maybe.withDefault "-"

        maxNumberOfNodes =
            case license.maxNodes of
                Just maxNodes ->
                    "a maximum number of " ++ String.fromInt maxNodes ++ " nodes"

                Nothing ->
                    "an unlimited number of nodes"

        pluginsTableUncategorized =
            let
                pluginListElement p =
                    tr []
                        [ td []
                            [ text p.plugin.description
                            , text " "
                            , em [] [ text <| "(" ++ p.plugin.id ++ ")" ]
                            ]
                        , td []
                            [ case p.licenseInfo of
                                PluginLicense l ->
                                    text <| posixToDateString model.zone l.endDate

                                NearExpiration msg ->
                                    text msg
                            ]
                        ]
            in
            li []
                [ div
                    [ class "col-sm-6 mt-2 me-2" ]
                    [ table
                        [ class "display dataTable mb-2" ]
                        [ thead []
                            [ tr [ class "head" ]
                                [ th [ attribute "data-dt-column" "1", attribute "colspan" "1", attribute "rowspan" "1" ]
                                    [ div [ class "dt-column-header" ]
                                        [ span [ class "dt-column-title" ] [ text "Plugin" ]
                                        , span [ class "dt-column-order" ] []
                                        ]
                                    ]
                                , th [ attribute "data-dt-column" "1", attribute "colspan" "1", attribute "rowspan" "1" ]
                                    [ div [ class "dt-column-header" ]
                                        [ span [ class "dt-column-title" ] [ text "Expiration date" ]
                                        , span [ class "dt-column-order" ] []
                                        ]
                                    ]
                                ]
                            ]
                        , tbody [] (pluginList |> List.map pluginListElement)
                        ]
                    ]
                ]
    in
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
            , div [] [ text ("Licensee(s): " ++ licensees) ]
            , div [] [ text ("Your license allows for " ++ maxNumberOfNodes ++ ",") ]
            , div [] [ text "as well as access to the following plugins:" ]
            , pluginsTableUncategorized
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
