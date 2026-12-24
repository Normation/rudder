port module Groups exposing (..)

import Browser
import Dict.Extra
import GroupRelatedRules.DataTypes exposing (GroupId)
import Groups.ApiCalls exposing (..)
import Groups.DataTypes exposing (..)
import Groups.Init exposing (init)
import Groups.View exposing (view)
import Groups.ViewUtils exposing (..)
import Http exposing (..)
import Maybe
import Maybe.Extra
import Rudder.Filters as Filters
import Rudder.Table exposing (OutMsg(..))
import Task
import Time
import Time.DateTime
import Time.Iso8601
import Ui.Datatable exposing (getAllCats)



-- PORTS / SUBSCRIPTIONS


port errorNotification : String -> Cmd msg


port initTooltips : () -> Cmd msg


port pushUrl : ( String, String ) -> Cmd msg


port displayCategoryDetails : String -> Cmd msg


port displayGroupDetails : String -> Cmd msg


port adjustComplianceCols : () -> Cmd msg


port createGroupModal : () -> Cmd msg


port closeModal : (() -> msg) -> Sub msg


port loadGroupTable : (() -> msg) -> Sub msg


port readUrl : (String -> msg) -> Sub msg



-- the Lift template took over the right panel: stop displaying the group table there


port displayExternalTemplate : (() -> msg) -> Sub msg


subscriptions : Model -> Sub Msg
subscriptions _ =
    Sub.batch
        [ closeModal (\_ -> CloseModal)
        , loadGroupTable (\_ -> LoadGroupTable)
        , readUrl (\s -> OpenGroupDetails (GroupId s))
        , displayExternalTemplate (\_ -> DisplayExternalTemplate)
        ]


main =
    Browser.element
        { init = init
        , view = view
        , update = update
        , subscriptions = subscriptions
        }



--
-- update loop --
--


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        OpenModal ->
            let
                ui =
                    model.ui

                -- we need to reload to make sure we are not in a details page, or else some external elements will replace our Elm dom elements
            in
            ( { model | mode = Loading, groupsCompliance = NoGroupsCompliance, ui = { ui | modal = ExternalModal, loadingGroups = True } }, createGroupModal () )

        CloseModal ->
            let
                ui =
                    model.ui

                -- when the modal did create an item, the Lift template owns the right panel and we
                -- must not fetch the compliance of a table we are not displaying. Else, OpenModal
                -- emptied the compliance, so the table needs a full reload to leave its loading state
                reloadTable =
                    model.mode /= ExternalTemplate
            in
            ( { model | ui = { ui | modal = NoModal, loadingGroups = True } }, getGroupsTree model reloadTable )

        DisplayExternalTemplate ->
            ( { model | mode = ExternalTemplate }, Cmd.none )

        LoadGroupTable ->
            let
                ui =
                    model.ui

                treeLoaded =
                    model.groupsTree.id == rootGroupCategoryId

                newModel =
                    if treeLoaded then
                        { model | mode = GroupTable, ui = { ui | loadingGroups = False } }
                            |> updateGroupsTableData

                    else
                        { model | mode = Loading, ui = { ui | loadingGroups = True } }

                actions =
                    case model.groupsCompliance of
                        NoGroupsCompliance ->
                            if treeLoaded then
                                getGroupsCompliance (specialGroupTargetIds model.groupsTree |> TargetFilterAll) model

                            else
                                Cmd.none

                        _ ->
                            Cmd.none
            in
            ( newModel, actions )

        OpenGroupDetails groupId ->
            ( { model | mode = ExternalTemplate }, Cmd.batch [ pushUrl ( getIdAnchorKey groupId.value, groupId.value ), displayGroupDetails groupId.value ] )

        OpenCategoryDetails catId ->
            ( { model | mode = ExternalTemplate }, Cmd.batch [ pushUrl ( "", "" ), displayCategoryDetails catId ] )

        GetGroupsTreeResult res chainInitTable ->
            case res of
                Ok r ->
                    let
                        ui =
                            model.ui

                        newUi =
                            { ui | loadingGroups = True }

                        newModel =
                            { model
                                | groupsTree = r
                                , mode =
                                    if model.mode == Loading then
                                        GroupTable

                                    else
                                        model.mode
                                , ui = newUi
                            }

                        -- fetch compliance only when it has not already been fetched (potentially with no rights)
                        chainCompliance =
                            case newModel.groupsCompliance of
                                GroupsCompliance _ ->
                                    False

                                _ ->
                                    chainInitTable
                    in
                    ( newModel |> updateGroupsTableData
                    , Cmd.batch
                        (initTooltips ()
                            :: (if chainCompliance then
                                    [ getGroupsCompliance (specialGroupTargetIds newModel.groupsTree |> TargetFilterAll) newModel ]

                                else
                                    []
                               )
                        )
                      -- reload the table each time we have a new groups tree
                    )

                Err err ->
                    processApiError "Getting groups tree" err model

        GetGroupsComplianceResult res ->
            case res of
                Ok r ->
                    let
                        modelUi =
                            model.ui

                        groupsCompliance =
                            Dict.Extra.fromListBy (.id >> .value) r
                    in
                    ( { model
                        | groupsCompliance = GroupsCompliance groupsCompliance
                        , ui = { modelUi | loadingGroups = False }
                      }
                        |> updateGroupsTableData
                    , Cmd.batch [ adjustComplianceCols (), initTooltips () ]
                    )

                Err err ->
                    let
                        ( newModel, cmd ) =
                            processComplianceApiError err model
                    in
                    ( newModel |> updateGroupsTableData, cmd )

        UpdateGroupFoldedFilters categoryId ->
            let
                ui =
                    model.ui

                filters =
                    foldUnfoldCategory model.ui.groupFilters categoryId

                newUi =
                    { ui | groupFilters = filters }
            in
            ( { model | ui = newUi }, initTooltips () )

        UpdateGroupSearchFilters search ->
            let
                ui =
                    model.ui

                groupFilters =
                    ui.groupFilters

                newGroupFilters =
                    { groupFilters | filter = search }

                newUi =
                    { ui | groupFilters = newGroupFilters }
            in
            ( { model | ui = newUi } |> updateGroupsTableFilter, initTooltips () )

        FoldAllCategories filters ->
            let
                -- remove rootGroupCategoryId because we can't fold/unfold root category
                catIds =
                    getAllCats model.groupsTree
                        |> List.map .id
                        |> List.filter (\id -> id /= rootGroupCategoryId)

                foldedCat =
                    filters.folded
                        |> List.filter (\id -> id /= rootGroupCategoryId)

                ui =
                    model.ui

                newState =
                    if List.length foldedCat == List.length catIds then
                        False

                    else
                        True

                foldedList =
                    { filters
                        | folded =
                            if newState then
                                catIds

                            else
                                []
                    }
            in
            ( { model | ui = { ui | groupFilters = foldedList } }, initTooltips () )

        RudderTableMsg tableMsg ->
            let
                ( groupsTable, tabMsg, outMsgOpt ) =
                    Rudder.Table.update tableMsg model.groupsTable
            in
            handleOutMsg model groupsTable tabMsg outMsgOpt

        ExportCsvWithCurrentDate time ->
            let
                timeStr =
                    time
                        |> Time.DateTime.fromPosix
                        |> Time.Iso8601.fromDateTime
                        -- remove millis
                        |> String.toList
                        |> List.take 10
                        |> String.fromList

                filename =
                    "rudder_groups_" ++ timeStr

                ( groupsTable, tabMsg, outMsgOpt ) =
                    Rudder.Table.updateExportToCsv model.groupsTable filename
            in
            handleOutMsg model groupsTable tabMsg outMsgOpt


handleOutMsg : Model -> Rudder.Table.Model GroupWithCompliance Msg -> Cmd Msg -> Maybe (OutMsg Msg) -> ( Model, Cmd Msg )
handleOutMsg model groupsTable tabMsg outMsgOpt =
    case outMsgOpt of
        Just (OnHtml parentMsg) ->
            let
                ( newModel, newMsg ) =
                    update parentMsg { model | groupsTable = groupsTable }
            in
            ( newModel, Cmd.batch [ tabMsg, newMsg ] )

        Just CsvExportRequested ->
            ( { model | groupsTable = groupsTable }, Task.perform ExportCsvWithCurrentDate Time.now )

        _ ->
            ( { model | groupsTable = groupsTable }, tabMsg )


updateGroupsTableFilter : Model -> Model
updateGroupsTableFilter model =
    let
        searchFieldGroups g =
            [ g.id.value
            , g.name
            ]
                ++ Maybe.Extra.toList g.category
                ++ Maybe.Extra.toList (Maybe.map (getCategoryName model.groupsTree) g.category)

        search =
            model.ui.groupFilters.filter

        predicate =
            Filters.applyString search (Filters.byValues searchFieldGroups)
    in
    { model | groupsTable = Rudder.Table.updateDataWithFilter predicate model.groupsTable }


processComplianceApiError : Error -> Model -> ( Model, Cmd Msg )
processComplianceApiError err ({ ui } as model) =
    case err of
        Http.BadStatus 401 ->
            ( { model | groupsCompliance = NoGroupsComplianceRights, ui = { ui | loadingGroups = False } }, Cmd.none )

        Http.BadStatus 403 ->
            ( { model | groupsCompliance = NoGroupsComplianceRights, ui = { ui | loadingGroups = False } }, Cmd.none )

        _ ->
            processApiError "getting group compliance" err model


processApiError : String -> Error -> Model -> ( Model, Cmd Msg )
processApiError apiName err model =
    let
        message =
            case err of
                Http.BadUrl url ->
                    "The URL " ++ url ++ " was invalid"

                Http.Timeout ->
                    "Unable to reach the server, try again"

                Http.NetworkError ->
                    "Unable to reach the server, check your network connection"

                Http.BadStatus 500 ->
                    "The server had a problem, try again later"

                Http.BadStatus 400 ->
                    "Verify your information and try again"

                Http.BadStatus _ ->
                    "Unknown error"

                Http.BadBody errorMessage ->
                    errorMessage
    in
    ( model, errorNotification ("Error when " ++ apiName ++ ", details: \n" ++ message) )
