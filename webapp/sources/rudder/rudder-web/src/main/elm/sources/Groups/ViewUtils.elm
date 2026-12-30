module Groups.ViewUtils exposing (..)

import Compliance.Utils exposing (getAllComplianceValues)
import Dict exposing (Dict, get)
import GroupCompliance.DataTypes exposing (GroupId)
import Groups.DataTypes exposing (..)
import Html exposing (Attribute, Html, button, div, i, li, span, table, tbody, td, text, th, thead, tr, ul)
import Html.Attributes exposing (attribute, class, disabled, style)
import List.Extra
import Maybe
import Maybe.Extra
import NaturalOrdering
import Round
import Rudder.Table exposing (CsvExportOptions, buildOptions)
import Ui.Datatable exposing (Category, SortOrder(..), SubCategories(..), getAllCats, getAllElems)


getCategoryName : Category Group -> String -> String
getCategoryName groupTree id =
    let
        cat =
            List.Extra.find (.id >> (==) id) (getAllCats groupTree)
    in
    case cat of
        Just c ->
            c.name

        Nothing ->
            id


searchFieldGroups : Group -> Model -> List String
searchFieldGroups g model =
    [ g.id.value
    , g.name
    ]
        ++ Maybe.Extra.toList g.category
        ++ Maybe.Extra.toList (Maybe.map (getCategoryName model.groupsTree) g.category)


generateLoadingList : Html Msg
generateLoadingList =
    ul [ class "skeleton-loading" ]
        [ li [ style "width" "calc(100% - 25px)" ] [ i [] [], span [] [] ]
        , li [] [ i [] [], span [] [] ]
        , li [ style "width" "calc(100% - 95px)" ] [ i [] [], span [] [] ]
        , ul []
            [ li [ style "width" "calc(100% - 45px)" ] [ i [] [], span [] [] ]
            , li [ style "width" "calc(100% - 125px)" ] [ i [] [], span [] [] ]
            , li [] [ i [] [], span [] [] ]
            ]
        , li [] [ i [] [], span [] [] ]
        ]


foldedClass : Filters -> String -> String
foldedClass filters catId =
    if List.member catId filters.folded then
        " jstree-closed"

    else
        " jstree-open"


foldUnfoldCategory : Filters -> String -> Filters
foldUnfoldCategory filters catId =
    let
        foldedList =
            if List.member catId filters.folded then
                List.Extra.remove catId filters.folded

            else
                catId :: filters.folded
    in
    { filters | folded = foldedList }


getIdAnchorKey : String -> String
getIdAnchorKey id =
    if String.startsWith "special:" id || String.startsWith "policyServer:" id then
        "target"

    else
        "groupId"


getGroupLink : String -> String -> String
getGroupLink contextPath id =
    let
        anchorKey =
            getIdAnchorKey id
    in
    contextPath ++ """/secure/nodeManager/groups#{\"""" ++ anchorKey ++ """":\"""" ++ id ++ """"}"""


{-| Recomputes the groups table and its CSV export options when some data arrives every so often.
-}
updateGroupsTableData : Model -> Model
updateGroupsTableData model =
    let
        groupsList =
            model.groupsTree
                |> getAllElems

        toGroupWithCompliance : Group -> GroupWithCompliance
        toGroupWithCompliance group =
            let
                toCompliance : (GroupComplianceSummary -> ComplianceSummaryValue) -> GroupTableCompliance
                toCompliance field =
                    case model.groupsCompliance of
                        NoGroupsCompliance ->
                            NoGroupTableCompliance

                        NoGroupsComplianceRights ->
                            NoGroupTableComplianceRights

                        GroupsCompliance c ->
                            case Dict.get group.id.value c of
                                Just d ->
                                    GroupTableCompliance (field d)

                                _ ->
                                    NoGroupTableCompliance
            in
            { id = group.id
            , name = group.name
            , category =
                Maybe.map (getCategoryName model.groupsTree) group.category
            , globalCompliance =
                toCompliance .global
            , targetedCompliance =
                toCompliance .targeted
            }

        data =
            List.map toGroupWithCompliance groupsList
    in
    { model
        | groupsTable = Rudder.Table.updateData data model.groupsTable
        , csvExportOptions = toCsvExportOptions data
    }


toCsvExportOptions : List GroupWithCompliance -> CsvExportOptions GroupWithCompliance Msg
toCsvExportOptions groups =
    let
        {-
           For some reason, table data is not loaded if the user loads the elm app in the state where
           a given group's details are displayed on the right pane, e.g.
           by opening the link rudder/secure/nodeManager/groups#{"groupId":"all-nodes-with-cfengine-agent"}
           (i.e. without visiting rudder/secure/nodeManager/groups, and clicking on the group from the table or the tree).
           The "isDisabled" condition ensures that the export button is enabled if and only if table data is available.
        -}
        isDisabled =
            List.isEmpty groups

        withExport =
            if isDisabled then
                buildOptions.withCsvExportHtml { entryToStringList = entryToStringList, html = disabledCsvExportButton }

            else
                buildOptions.withCsvExport { entryToStringList = entryToStringList }
    in
    buildOptions.newOptions |> withExport |> .csvExport


disabledCsvExportButton : Html msg
disabledCsvExportButton =
    div
        [ class "btn-group" ]
        [ button
            [ disabled True
            , attribute "data-bs-toggle" "tooltip"
            , attribute "data-bs-placement" "bottom"
            , attribute
                "data-bs-original-title"
                "The groups tree was not loaded. Close the group details view on the right pane in order to load the groups tree."
            , style "pointer-events" "auto"
            , attribute "aria-label" "Export CSV"
            , class "btn btn-primary export-dropdown-toggle dropdown-toggle"
            ]
            [ span [ class "me-2 fa fa-file-download" ] []
            , span [ class "me-2" ] [ text "Export CSV" ]
            ]
        ]


entryToStringList : GroupWithCompliance -> List String
entryToStringList group =
    [ group.name
    , group.category |> Maybe.withDefault ""
    , group.globalCompliance |> complianceToString
    , group.targetedCompliance |> complianceToString
    ]


complianceToString : GroupTableCompliance -> String
complianceToString compliance =
    case compliance of
        GroupTableCompliance c ->
            if complianceDataAvailable c then
                Round.round 2 c.compliance ++ "%"

            else
                "No data available"

        NoGroupTableComplianceRights ->
            "No rights"

        NoGroupTableCompliance ->
            "Loading..."


complianceDataAvailable : ComplianceSummaryValue -> Bool
complianceDataAvailable compliance =
    let
        allComplianceValues =
            getAllComplianceValues compliance.complianceDetails
    in
    if
        allComplianceValues.okStatus.value
            + allComplianceValues.nonCompliant.value
            + allComplianceValues.error.value
            + allComplianceValues.unexpected.value
            + allComplianceValues.pending.value
            + allComplianceValues.reportsDisabled.value
            + allComplianceValues.noReport.value
            == 0
    then
        False

    else
        True
