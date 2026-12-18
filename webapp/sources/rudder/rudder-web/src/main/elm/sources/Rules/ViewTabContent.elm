module Rules.ViewTabContent exposing (..)

import Html exposing (..)
import Html.Attributes exposing (attribute, class, type_)
import Html.Events exposing (onClick)
import Html.Lazy
import Rules.DataTypes exposing (..)
import Rules.ViewRepairedReports exposing (technicalLogsTab)
import Rules.ViewTabDirectives exposing (directivesComplianceTab, selectDirectivesTab)
import Rules.ViewTabGroups exposing (groupsTab)
import Rules.ViewTabHistory exposing (historyTab)
import Rules.ViewTabInformation exposing (informationTab)
import Rules.ViewTabNodes exposing (nodesTab)
import Ui.Datatable exposing (generateLoadingTable)



--
-- This file contains all methods to display the details of the selected rule.
--


tabContent : Model -> RuleDetails -> Html Msg
tabContent model details =
    case details.tab of
        Information ->
            informationTab model details

        ComplianceTab tab ->
            viewComplianceTab model details tab

        Directives ->
            selectDirectivesTab details model

        Groups ->
            groupsTab model details

        TechnicalLogs ->
            technicalLogsTab model details

        Rules ->
            div [] []

        History ->
            historyTab model.historyTable


viewComplianceTab : Model -> RuleDetails -> ComplianceTab -> Html Msg
viewComplianceTab model details compliance =
    case compliance of
        ComplianceTabDetails c sortBy ->
            viewComplianceTabDetails model details c sortBy

        ComplianceTabNoRights ->
            div [ class "tab-table-content" ]
                [ div [ class "callout-fade callout-warning" ]
                    [ i [ class "fa fa-warning me-2" ] []
                    , text "You have no rights to see the compliance of this rule."
                    ]
                ]

        ComplianceTabLoading ->
            generateLoadingTable True 2


viewComplianceTabDetails : Model -> RuleDetails -> RuleCompliance -> ComplianceSortBy -> Html Msg
viewComplianceTabDetails model details compliance sortBy =
    div [ class "tab-table-content" ]
        (List.append
            [ ul [ class "nav nav-underline" ]
                [ li [ class "nav-item" ]
                    [ button
                        [ attribute "role" "tab"
                        , type_ "button"
                        , class
                            ("nav-link "
                                ++ (if sortBy == ByDirective then
                                        " active"

                                    else
                                        ""
                                   )
                            )
                        , onClick (UpdateRuleForm { details | tab = ComplianceTab (ComplianceTabDetails compliance ByDirective) })
                        ]
                        [ text "By directive" ]
                    ]
                , li [ class "nav-item" ]
                    [ button
                        [ attribute "role" "tab"
                        , type_ "button"
                        , class
                            ("nav-link "
                                ++ (if sortBy == ByNode then
                                        " active"

                                    else
                                        ""
                                   )
                            )
                        , onClick (UpdateRuleForm { details | tab = ComplianceTab (ComplianceTabDetails compliance ByNode) })
                        ]
                        [ text "By node" ]
                    ]
                ]
            ]
            [ case sortBy of
                ByDirective ->
                    Html.Lazy.lazy (directivesComplianceTab details compliance) model

                ByNode ->
                    Html.Lazy.lazy (nodesTab details compliance) model
            ]
        )
