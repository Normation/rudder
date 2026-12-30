module GroupCompliance.View exposing (..)

import GroupCompliance.DataTypes exposing (..)
import GroupCompliance.ViewNodesCompliance exposing (..)
import GroupCompliance.ViewRulesCompliance exposing (..)
import GroupCompliance.ViewUtils exposing (..)
import Html exposing (..)
import Html.Attributes exposing (..)
import Html.Events exposing (onClick)
import Html.Lazy
import List


view : Model -> Html Msg
view model =
    if model.ui.noRights then
        div [ class "alert alert-warning" ]
            [ i [ class "fa fa-exclamation-triangle" ] []
            , text "You don't have the rights to read compliance for this group."
            ]

    else
        div [ class "tab-table-content" ]
            (List.append
                [ ul [ class "nav nav-underline" ]
                    [ li [ class "nav-item" ]
                        [ button
                            [ attribute "role" "tab"
                            , type_ "button"
                            , class
                                ("nav-link "
                                    ++ (if model.ui.viewMode == RulesView then
                                            " active"

                                        else
                                            ""
                                       )
                                )
                            , onClick (ChangeViewMode RulesView)
                            ]
                            [ text "By rule" ]
                        ]
                    , li [ class "nav-item" ]
                        [ button
                            [ attribute "role" "tab"
                            , type_ "button"
                            , class
                                ("nav-link "
                                    ++ (if model.ui.viewMode == NodesView then
                                            " active"

                                        else
                                            ""
                                       )
                                )
                            , onClick (ChangeViewMode NodesView)
                            ]
                            [ text "By node" ]
                        ]
                    ]
                ]
                [ case model.ui.viewMode of
                    RulesView ->
                        Html.Lazy.lazy displayRulesComplianceTable model

                    NodesView ->
                        Html.Lazy.lazy displayNodesComplianceTable model
                ]
            )
