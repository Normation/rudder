port module Rules exposing (..)

import Browser
import Browser.Navigation as Nav
import Date
import Dict
import Dict.Extra
import EventLogs.ApiCalls exposing (getEventLogs, processEventLogsApiError)
import EventLogs.DataTypes exposing (ContextPath(..), EventLogsMsg(..))
import File.Download
import Http exposing (..)
import Json.Encode exposing (..)
import List.Extra
import Maybe.Extra exposing (isNothing)
import Random
import Result
import Rudder.Filters
import Rudder.Table exposing (CsvExportType(..), OutMsg(..), updateData)
import Rules.ApiCalls exposing (..)
import Rules.ChangeRequest exposing (ChangeRequestSettings, initCrSettings)
import Rules.DataTypes exposing (..)
import Rules.Init exposing (init)
import Rules.View exposing (view)
import Rules.ViewUtils exposing (..)
import Task
import UUID
import Ui.Datatable exposing (Category, SortOrder(..), SubCategories(..))



-- PORTS / SUBSCRIPTIONS


port linkSuccessNotification : Value -> Cmd msg


port successNotification : String -> Cmd msg


port warningNotification : String -> Cmd msg


port errorNotification : String -> Cmd msg


port pushUrl : ( String, String ) -> Cmd msg


port initTooltips : String -> Cmd msg


port readUrl : (( String, String ) -> msg) -> Sub msg


port copy : String -> Cmd msg


subscriptions : Model -> Sub Msg
subscriptions _ =
    Sub.batch
        [ readUrl
            (\( kind, id ) ->
                case kind of
                    "rule" ->
                        OpenRuleDetails (RuleId id) False

                    "ruleCategory" ->
                        OpenCategoryDetails id False

                    _ ->
                        Ignore
            )
        ]


main =
    Browser.element
        { init = init
        , view = view
        , update = update
        , subscriptions = subscriptions
        }


generator : Random.Generator String
generator =
    Random.map UUID.toString UUID.generator


defaultRulesUI =
    RuleDetailsUI False False (Tag "" "") Dict.empty



--
-- update loop --
--


update : Msg -> Model -> ( Model, Cmd Msg )
update msg model =
    case msg of
        Copy s ->
            ( model, copy s )

        -- utility methods
        -- Generate random id
        GenerateId nextMsg ->
            ( model, Random.generate nextMsg generator )

        -- Do an API call
        CallApi saving call ->
            let
                ui =
                    model.ui

                newModel =
                    { model | ui = { ui | saving = saving } }
            in
            ( newModel, call model )

        -- neutral element
        Ignore ->
            ( model, Cmd.none )

        -- UI high level stuff: list rules and other elements needed (groups, directives...)
        GetRulesResult res ->
            case res of
                Ok r ->
                    ( { model
                        | rulesTree = r
                        , mode =
                            if model.mode == Loading then
                                RuleTable

                            else
                                model.mode
                      }
                        |> updateRulesTableData
                    , initTooltips ""
                    )

                Err err ->
                    processApiError "Getting Rules tree" err model

        GetPolicyModeResult res ->
            case res of
                Ok p ->
                    ( { model | policyMode = p } |> updateRulesTableData
                    , initTooltips ""
                    )

                Err err ->
                    processApiError "Getting Policy Mode" err model

        GetEnableChangeMsg res ->
            case res of
                Ok setting ->
                    let
                        ui =
                            model.ui

                        initCr =
                            initCrSettings

                        settings =
                            case model.ui.crSettings of
                                Just s ->
                                    Just { s | enableChangeMessage = setting }

                                Nothing ->
                                    Just { initCr | enableChangeMessage = setting }
                    in
                    ( { model | ui = { ui | crSettings = settings } }
                    , Cmd.none
                    )

                Err err ->
                    processApiError "Getting change request settings `enable_change_message`" err model

        GetMandatoryMsg res ->
            case res of
                Ok setting ->
                    let
                        ui =
                            model.ui

                        initCr =
                            initCrSettings

                        settings =
                            case model.ui.crSettings of
                                Just s ->
                                    Just { s | mandatoryChangeMessage = setting }

                                Nothing ->
                                    Just { initCr | mandatoryChangeMessage = setting }
                    in
                    ( { model | ui = { ui | crSettings = settings } }
                    , Cmd.none
                    )

                Err err ->
                    processApiError "Getting change request settings `mandatory_change_message`" err model

        GetMsgPrompt res ->
            case res of
                Ok setting ->
                    let
                        ui =
                            model.ui

                        crSettings =
                            ui.crSettings

                        initCr =
                            initCrSettings

                        settings =
                            case model.ui.crSettings of
                                Just s ->
                                    Just { s | changeMessagePrompt = setting }

                                Nothing ->
                                    Just { initCr | changeMessagePrompt = setting }
                    in
                    ( { model | ui = { ui | crSettings = settings } }
                    , Cmd.none
                    )

                Err err ->
                    processApiError "Getting change request settings `change_message_prompt`" err model

        GetEnableCr res ->
            case res of
                Ok settingEnabledCR ->
                    let
                        ui =
                            model.ui

                        getPendingCR =
                            case ( model.mode, settingEnabledCR ) of
                                ( RuleForm details, True ) ->
                                    getPendingChangeRequests model details.rule.id

                                _ ->
                                    Cmd.none

                        initCr =
                            initCrSettings

                        settings =
                            case model.ui.crSettings of
                                Just s ->
                                    Just { s | enableChangeRequest = settingEnabledCR }

                                Nothing ->
                                    Just { initCr | enableChangeRequest = settingEnabledCR }
                    in
                    ( { model | ui = { ui | crSettings = settings } }
                    , getPendingCR
                    )

                Err err ->
                    processApiError "Getting change request settings `enable_change_request`" err model

        GetPendingChangeRequests res ->
            case res of
                Ok cr ->
                    let
                        ui =
                            model.ui

                        initCr =
                            initCrSettings

                        newUi =
                            case ui.crSettings of
                                Just settings ->
                                    { ui | crSettings = Just { settings | pendingChangeRequests = cr } }

                                Nothing ->
                                    { ui | crSettings = Just { initCr | pendingChangeRequests = cr } }
                    in
                    ( { model | ui = newUi }, Cmd.none )

                Err err ->
                    processApiError "Getting pending change requests" err model

        GetGroupsTreeResult res ->
            case res of
                Ok t ->
                    ( { model | groupsTree = t }
                    , Cmd.none
                    )

                Err err ->
                    processApiError "Getting Groups tree" err model

        GetTechniquesTreeResult res ->
            case res of
                Ok ( t, d ) ->
                    let
                        modelUi =
                            model.ui
                    in
                    ( { model | techniquesTree = t, directives = Dict.Extra.fromListBy (.id >> .value) (List.concatMap .directives d), ui = { modelUi | loadingRules = False } }
                    , Cmd.none
                    )

                Err err ->
                    processApiError "Getting Directives tree" err model

        GetRuleDetailsResult res ->
            case res of
                Ok r ->
                    let
                        newModel =
                            { model | mode = RuleForm (RuleDetails (Just r) r Information defaultRulesUI Nothing Nothing []) }

                        getPendingCR =
                            case model.ui.crSettings of
                                Nothing ->
                                    Cmd.none

                                Just settings ->
                                    if settings.enableChangeRequest then
                                        getPendingChangeRequests newModel r.id

                                    else
                                        Cmd.none

                        getChanges =
                            case Maybe.andThen .interval model.latest of
                                Nothing ->
                                    []

                                Just interval ->
                                    [ getRepairedReports newModel r.id interval.start interval.end ]
                    in
                    ( newModel, Cmd.batch (getRuleNodesDirectives r.id newModel :: getPendingCR :: getChanges) )

                Err err ->
                    processApiError "Getting Rule details" err model

        GetCategoryDetailsResult res ->
            case res of
                Ok c ->
                    ( { model | mode = CategoryForm (CategoryDetails (Just c) c (getParentCategoryId (getListCategories model.rulesTree) c.id) Information) }, Cmd.none )

                Err err ->
                    processApiError "Getting Rule category details" err model

        GetNodesList res ->
            case res of
                Ok nodes ->
                    ( { model | nodes = Dict.Extra.fromListBy .id nodes }, Cmd.none )

                Err err ->
                    processApiError "Getting Nodes list" err model

        OpenRuleDetails rId True ->
            let
                modelUI =
                    model.ui
            in
            ( model, Cmd.batch [ getRuleDetails model rId, pushUrl ( "rule", rId.value ) ] )

        OpenRuleDetails rId False ->
            ( model, getRuleDetails model rId )

        OpenCategoryDetails category True ->
            ( model, Cmd.batch [ getRulesCategoryDetails model category, pushUrl ( "ruleCategory", category ) ] )

        OpenCategoryDetails category False ->
            ( model, getRulesCategoryDetails model category )

        CloseDetails ->
            ( { model | mode = RuleTable }, pushUrl ( "", "" ) )

        GetRulesComplianceResult res ->
            case res of
                Ok r ->
                    ( updateRulesCompliance r model
                    , initTooltips ""
                    )

                Err err ->
                    let
                        ( newModel, cmd ) =
                            processComplianceApiError err model
                    in
                    ( newModel |> updateRulesTableData, cmd )

        GetLatestChanges res ->
            case res of
                Ok r ->
                    ( { model | latest = Just r } |> updateRulesTableData
                    , initTooltips ""
                    )

                Err err ->
                    processApiError "Getting changes" err model

        GetInterval res ->
            case res of
                Ok r ->
                    ( { model | intervals = Just r }
                    , initTooltips ""
                    )

                Err err ->
                    processApiError "Getting changes intervals" err model

        GetRuleChanges res ->
            case res of
                Ok r ->
                    ( { model | changes = r } |> updateRulesTableData
                    , initTooltips ""
                    )

                Err err ->
                    processApiError "Getting changes" err model

        GetRuleNodesDirectivesResult id res ->
            case res of
                Ok r ->
                    case model.mode of
                        RuleForm details ->
                            let
                                newDetails =
                                    { details | numberOfNodes = Just r.numberOfNodes, numberOfDirectives = Just r.numberOfDirectives }
                            in
                            ( { model | mode = RuleForm newDetails }, initTooltips "" )

                        _ ->
                            ( model, Cmd.none )

                Err err ->
                    processApiError ("Getting rule nodes and directives of Rule " ++ id.value) err model

        GetRuleComplianceResult id res ->
            case res of
                Ok r ->
                    updateRuleComplianceDetails r model

                Err err ->
                    let
                        ( newModel, cmd ) =
                            processComplianceDetailApiError err id model
                    in
                    ( newModel, cmd )

        GetRepairedReportsResult id start end res ->
            case res of
                Ok r ->
                    case model.mode of
                        RuleForm details ->
                            let
                                newDetails =
                                    { details | reports = r }
                            in
                            ( { model | mode = RuleForm newDetails }, initTooltips "" )

                        _ ->
                            ( model, Cmd.none )

                Err err ->
                    processApiError ("Getting changes  of Rule " ++ id.value) err model

        UpdateCategoryForm details ->
            case model.mode of
                CategoryForm _ ->
                    ( { model | mode = CategoryForm details }, initTooltips "" )

                _ ->
                    ( model, Cmd.none )

        SelectGroup targetId includeBool ->
            let
                groupId =
                    toRuleTarget targetId

                updateTargets : Rule -> Rule
                updateTargets r =
                    let
                        ( include, exclude ) =
                            case r.targets of
                                [ Composition (Or i) (Or e) ] ->
                                    ( i, e )

                                targets ->
                                    ( targets, [] )

                        isIncluded =
                            List.member groupId include

                        isExcluded =
                            List.member groupId exclude

                        ( newInclude, newExclude ) =
                            case ( includeBool, isIncluded, isExcluded ) of
                                ( True, True, _ ) ->
                                    ( List.Extra.remove groupId include, exclude )

                                ( True, _, True ) ->
                                    ( groupId :: include, List.Extra.remove groupId exclude )

                                ( False, True, _ ) ->
                                    ( List.Extra.remove groupId include, groupId :: exclude )

                                ( False, _, True ) ->
                                    ( include, List.Extra.remove groupId exclude )

                                ( True, False, False ) ->
                                    ( groupId :: include, exclude )

                                ( False, False, False ) ->
                                    ( include, groupId :: exclude )
                    in
                    { r | targets = [ Composition (Or newInclude) (Or newExclude) ] }
            in
            case model.mode of
                RuleForm details ->
                    ( { model | mode = RuleForm { details | rule = updateTargets details.rule } }, initTooltips "" )

                _ ->
                    ( model, Cmd.none )

        UpdateRuleForm details ->
            case model.mode of
                RuleForm _ ->
                    let
                        contextPath =
                            ContextPath model.contextPath

                        callGetActivities =
                            getEventLogs (Just details.rule.id.value) 100 contextPath (Just "rules")
                    in
                    ( { model | mode = RuleForm details }
                    , Cmd.batch
                        [ initTooltips ""
                        , Cmd.map HistoryMessage callGetActivities
                        ]
                    )

                _ ->
                    ( model, Cmd.none )

        SaveEnabledRule ->
            case model.mode of
                RuleForm details ->
                    let
                        rule =
                            details.originRule

                        cmdAction =
                            case rule of
                                Just oR ->
                                    saveStatusAction { oR | enabled = True } model

                                Nothing ->
                                    initTooltips ""
                    in
                    ( model, cmdAction )

                _ ->
                    ( model, Cmd.none )

        SaveDisabledRule ->
            case model.mode of
                RuleForm details ->
                    let
                        rule =
                            details.originRule

                        cmdAction =
                            case rule of
                                Just oR ->
                                    saveStatusAction { oR | enabled = False } model

                                Nothing ->
                                    initTooltips ""
                    in
                    ( model, cmdAction )

                _ ->
                    ( model, Cmd.none )

        NewRule id ->
            let
                rule =
                    Rule id "" "rootRuleCategory" "" "" True False [] [] "" (RuleStatus "" Nothing) [] Nothing Nothing

                ruleDetails =
                    RuleDetails Nothing rule Information { defaultRulesUI | editGroups = True, editDirectives = True } Nothing Nothing []
            in
            ( { model | mode = RuleForm ruleDetails }, initTooltips "" )

        NewCategory id ->
            let
                category =
                    Category id "" "" (SubCategories []) []

                categoryDetails =
                    CategoryDetails Nothing category "rootRuleCategory" Information
            in
            ( { model | mode = CategoryForm categoryDetails }, initTooltips "" )

        SaveRuleDetails unknownTargets (Ok ruleDetails) ->
            case model.mode of
                RuleForm details ->
                    let
                        action =
                            case details.originRule of
                                Just _ ->
                                    "saved"

                                Nothing ->
                                    "created"

                        ui =
                            details.ui

                        modelUi =
                            model.ui

                        defaultNotif =
                            successNotification ("Rule '" ++ ruleDetails.name ++ "' successfully " ++ action)

                        ( crSettings, successNotif ) =
                            case modelUi.crSettings of
                                Just cr ->
                                    ( Just { cr | message = "" }
                                    , if cr.enableChangeRequest then
                                        case ruleDetails.changeRequestId of
                                            Just id ->
                                                crNotification model.contextPath id

                                            Nothing ->
                                                defaultNotif

                                      else
                                        defaultNotif
                                    )

                                Nothing ->
                                    ( modelUi.crSettings
                                    , defaultNotif
                                    )

                        unknownTargetsMsg =
                            if unknownTargets then
                                warningNotification "Unknown targets have been removed from this rule"

                            else
                                Cmd.none

                        newModel =
                            { model | mode = RuleForm { details | originRule = Just ruleDetails, rule = ruleDetails, ui = { ui | editDirectives = False, editGroups = False } }, ui = { modelUi | saving = False, crSettings = crSettings } }
                    in
                    ( newModel
                    , Cmd.batch
                        [ successNotif
                        , getRulesTree newModel
                        , getRuleComplianceDetails ruleDetails.id newModel
                        , getRuleNodesDirectives ruleDetails.id newModel
                        , unknownTargetsMsg
                        ]
                    )

                _ ->
                    ( model, Cmd.none )

        SaveRuleDetails unknownTargets (Err err) ->
            let
                ( errorModel, errorMsg ) =
                    processApiError "Saving Rule" err model

                unknownTargetsMsg =
                    if unknownTargets then
                        warningNotification "Unknown targets have been removed from this rule"

                    else
                        Cmd.none
            in
            ( errorModel, Cmd.batch [ errorMsg, unknownTargetsMsg ] )

        SaveStatusAction (Ok ({ changeRequestId, name, id } as ruleDetails)) ->
            let
                ui =
                    model.ui

                action =
                    if ruleDetails.enabled then
                        "enabled"

                    else
                        "disabled"

                defaultNotification =
                    successNotification ("Rule '" ++ name ++ "' successfully " ++ action)
            in
            case ( model.mode, model.ui.crSettings ) of
                ( RuleForm r, Just s ) ->
                    let
                        crSettings =
                            Just { s | message = "" }

                        ( m, cmd ) =
                            case ( s.enableChangeRequest, changeRequestId ) of
                                ( True, Just crId ) ->
                                    ( model, crNotification model.contextPath crId )

                                _ ->
                                    ( { model | mode = RuleForm { r | originRule = Just ruleDetails, rule = ruleDetails }, ui = { ui | crSettings = crSettings } }, Cmd.batch [ defaultNotification, getRulesTree model ] )
                    in
                    ( { m | ui = { ui | crSettings = crSettings } }, cmd )

                ( RuleForm r, Nothing ) ->
                    ( { model | mode = RuleForm { r | originRule = Just ruleDetails, rule = ruleDetails } }, Cmd.batch [ defaultNotification, getRulesTree model ] )

                _ ->
                    ( model, Cmd.none )

        SaveStatusAction (Err err) ->
            processApiError "Changing rule state" err model

        SaveCategoryResult (Ok category) ->
            case model.mode of
                CategoryForm details ->
                    let
                        modelUi =
                            model.ui

                        oldCategory =
                            details.category

                        action =
                            case details.originCategory of
                                Just _ ->
                                    "saved"

                                Nothing ->
                                    "created"

                        newCategory =
                            { category | subElems = oldCategory.subElems, elems = oldCategory.elems }

                        newModel =
                            { model | mode = CategoryForm { details | originCategory = Just newCategory, category = newCategory }, ui = { modelUi | saving = False } }
                    in
                    ( newModel, Cmd.batch [ successNotification ("Category '" ++ category.name ++ "' successfully " ++ action), getRulesTree newModel ] )

                _ ->
                    ( model, Cmd.none )

        SaveCategoryResult (Err err) ->
            processApiError "Saving Category" err model

        DeleteRule (Ok { changeRequestId, id, name }) ->
            let
                ui =
                    model.ui

                defaultNotification =
                    successNotification ("Rule '" ++ name ++ "' successfully deleted")
            in
            case ( model.mode, model.ui.crSettings ) of
                ( RuleForm r, Just s ) ->
                    let
                        changeRequestNotification =
                            case changeRequestId of
                                Just crId ->
                                    crNotification model.contextPath crId

                                Nothing ->
                                    defaultNotification

                        ( mode, crSettings, cmd ) =
                            if r.rule.id == id && not s.enableChangeRequest then
                                ( RuleTable
                                , Just { s | message = "" }
                                , Cmd.batch [ defaultNotification, getRulesTree model, pushUrl ( "", "" ) ]
                                )

                            else if s.enableChangeRequest then
                                ( model.mode
                                , Just { s | message = "" }
                                , changeRequestNotification
                                )

                            else
                                ( model.mode
                                , Just { s | message = "" }
                                , Cmd.batch [ defaultNotification, getRulesTree model, pushUrl ( "", "" ) ]
                                )
                    in
                    ( { model | mode = mode, ui = { ui | crSettings = crSettings } }, cmd )

                ( RuleForm r, Nothing ) ->
                    let
                        newMode =
                            if r.rule.id == id then
                                RuleTable

                            else
                                model.mode
                    in
                    ( { model | mode = newMode }, Cmd.batch [ defaultNotification, getRulesTree model, pushUrl ( "", "" ) ] )

                _ ->
                    ( model, Cmd.none )

        DeleteRule (Err err) ->
            processApiError "Deleting Rule" err model

        DeleteCategory (Ok ( categoryId, categoryName )) ->
            case model.mode of
                CategoryForm c ->
                    let
                        newMode =
                            if c.category.id == categoryId then
                                RuleTable

                            else
                                model.mode

                        newModel =
                            { model | mode = newMode }
                    in
                    ( newModel, Cmd.batch [ successNotification ("Successfully deleted category '" ++ categoryName ++ "' (id: " ++ categoryId ++ ")"), getRulesTree newModel, pushUrl ( "", "" ) ] )

                _ ->
                    ( model, Cmd.none )

        DeleteCategory (Err err) ->
            processApiError "Deleting category" err model

        CloneRule rule ruleId ->
            let
                newModel =
                    case model.mode of
                        RuleForm _ ->
                            let
                                newRule =
                                    { rule | name = "Clone of " ++ rule.name, id = ruleId }

                                newRuleDetails =
                                    RuleDetails Nothing newRule Information defaultRulesUI Nothing Nothing []
                            in
                            { model | mode = RuleForm newRuleDetails }

                        _ ->
                            model
            in
            ( newModel, Cmd.none )

        OpenDeletionPopup rule ->
            case ( model.mode, model.ui.crSettings ) of
                ( RuleForm _, Just cr ) ->
                    deleteRuleModalState rule cr model

                ( RuleForm _, Nothing ) ->
                    ( model |> setModalState (DeletionValidation rule Nothing), Cmd.none )

                _ ->
                    ( model, Cmd.none )

        OpenDeletionPopupCat category ->
            case model.mode of
                CategoryForm _ ->
                    let
                        ui =
                            model.ui
                    in
                    ( { model | ui = { ui | modal = DeletionValidationCat category } }, Cmd.none )

                _ ->
                    ( model, Cmd.none )

        OpenDisablePopup ->
            case ( model.mode, model.ui.crSettings ) of
                ( RuleForm { rule }, Just cr ) ->
                    disableRuleModalState rule cr model

                ( RuleForm { rule }, Nothing ) ->
                    ( model |> setModalState (DisableValidation rule Nothing), Cmd.none )

                _ ->
                    ( model, Cmd.none )

        OpenEnablePopup ->
            case ( model.mode, model.ui.crSettings ) of
                ( RuleForm { rule }, Just cr ) ->
                    enableRuleModalState rule cr model

                ( RuleForm { rule }, Nothing ) ->
                    ( model |> setModalState (EnableValidation rule Nothing), Cmd.none )

                _ ->
                    ( model, Cmd.none )

        SaveRule rule ->
            case ( model.mode, model.ui.crSettings ) of
                ( RuleForm rd, Just cr ) ->
                    if cr.enableChangeMessage || cr.enableChangeRequest then
                        saveRuleModalState rd cr model

                    else
                        update (CallApi True (saveRuleDetails rule (Maybe.Extra.isNothing rd.originRule))) model

                ( RuleForm rd, Nothing ) ->
                    update (CallApi True (saveRuleDetails rule (Maybe.Extra.isNothing rd.originRule))) model

                _ ->
                    ( model, Cmd.none )

        ClosePopup callback ->
            let
                ui =
                    model.ui

                ( nm, cmd ) =
                    update callback { model | ui = { ui | modal = NoModal } }
            in
            ( nm, cmd )

        FoldAllCategories filters ->
            let
                -- remove "rootRuleCategory" because we can't fold/unfold root category
                catIds =
                    getListCategories model.rulesTree
                        |> List.map .id
                        |> List.filter (\id -> id /= "rootRuleCategory")

                foldedCat =
                    filters.treeFilters.folded
                        |> List.filter (\id -> id /= "rootRuleCategory")

                ui =
                    model.ui

                newState =
                    if List.length foldedCat == List.length catIds then
                        False

                    else
                        True

                treeFilters =
                    filters.treeFilters

                foldedList =
                    { filters
                        | treeFilters =
                            { treeFilters
                                | folded =
                                    if newState then
                                        catIds

                                    else
                                        []
                            }
                    }
            in
            ( { model | ui = { ui | isAllCatFold = newState, ruleFilters = foldedList } }, initTooltips "" )

        UpdateRuleFilters filters ->
            let
                ui =
                    model.ui
            in
            ( { model | ui = { ui | ruleFilters = filters } } |> updateRulesTableFilter, initTooltips "" )

        UpdateDirectiveFilters filters ->
            let
                ui =
                    model.ui
            in
            ( { model | ui = { ui | directiveFilters = filters } }, initTooltips "" )

        UpdateGroupFilters filters ->
            let
                ui =
                    model.ui
            in
            ( { model | ui = { ui | groupFilters = filters } }, initTooltips "" )

        UpdateComplianceFilters filters ->
            let
                ui =
                    model.ui
            in
            ( { model | ui = { ui | complianceFilters = filters } }, initTooltips "" )

        SetComplianceTab details ->
            let
                newModel =
                    model |> setRuleDetailsComplianceTab ComplianceTabLoading
            in
            ( newModel, getRuleComplianceDetails details.rule.id newModel )

        ToggleRow rowId defaultSortId ->
            case model.mode of
                RuleForm r ->
                    let
                        ui =
                            r.ui

                        newDetails =
                            { ui
                                | openedRows =
                                    if Dict.member rowId r.ui.openedRows then
                                        Dict.remove rowId r.ui.openedRows

                                    else
                                        Dict.insert rowId ( defaultSortId, Asc ) ui.openedRows
                            }

                        newMode =
                            RuleForm { r | ui = newDetails }

                        newModel =
                            { model | mode = newMode }
                    in
                    ( newModel, initTooltips "" )

                _ ->
                    ( model, initTooltips "" )

        GetRepairedReport ruleId selection ->
            let
                interval =
                    case selection of
                        Nothing ->
                            model.latest |> Maybe.andThen .interval

                        Just idChange ->
                            model.intervals |> Maybe.map .all |> Maybe.andThen (List.Extra.getAt idChange)
            in
            case interval of
                Nothing ->
                    ( model, Cmd.none )

                Just i ->
                    ( model, getRepairedReports model ruleId i.start i.end )

        ToggleRowSort rowId sortId order ->
            case model.mode of
                RuleForm r ->
                    let
                        ui =
                            r.ui

                        newDetails =
                            { ui | openedRows = Dict.update rowId (always (Just ( sortId, order ))) r.ui.openedRows }

                        newMode =
                            RuleForm { r | ui = newDetails }

                        newModel =
                            { model | mode = newMode }
                    in
                    ( newModel, initTooltips "" )

                _ ->
                    ( model, initTooltips "" )

        GoTo link ->
            ( model, Nav.load link )

        RefreshComplianceTable ruleId ->
            ( model, Cmd.batch [ getRuleComplianceDetails ruleId model, getRuleNodesDirectives ruleId model ] )

        RefreshReportsTable ruleId ->
            let
                getChanges =
                    case Maybe.andThen .interval model.latest of
                        Nothing ->
                            []

                        Just interval ->
                            [ getRepairedReports model ruleId interval.start interval.end ]
            in
            ( model, Cmd.batch getChanges )

        UpdateCrSettings settings ->
            let
                ui =
                    model.ui

                newModalState =
                    case ui.modal of
                        SaveAuditMsg c r oR s ->
                            SaveAuditMsg c r oR settings

                        DisableValidation r s ->
                            DisableValidation r (Just settings)

                        EnableValidation r s ->
                            EnableValidation r (Just settings)

                        DeletionValidation r s ->
                            DeletionValidation r (Just settings)

                        _ ->
                            ui.modal
            in
            ( { model | ui = { ui | crSettings = Just settings, modal = newModalState } }, Cmd.none )

        RudderTableMsg tableMsg ->
            let
                ( groupsTable, tabMsg, outMsgOpt ) =
                    Rudder.Table.update tableMsg model.rulesTable
            in
            handleOutMsg model groupsTable tabMsg outMsgOpt

        -- Export rules table to CSV
        ExportCsvWithCurrentDate exportType date ->
            let
                timeStr =
                    date |> Date.format "yyyy-MM-dd"

                filename =
                    "rudder_rules_" ++ timeStr

                ( groupsTable, tabMsg, outMsgOpt ) =
                    Rudder.Table.updateExportToCsv model.rulesTable exportType filename
            in
            handleOutMsg model groupsTable tabMsg outMsgOpt

        -- Export compliance sorted by directive of a single rule to CSV
        ExportRuleComplianceByDirective ruleId date ->
            let
                timeStr =
                    date |> Date.format "yyyy-MM-dd"

                filename =
                    "rudder_rule_" ++ ruleId.value ++ "_compliance_by_directive_" ++ timeStr ++ ".csv"

                cmd =
                    getRuleComplianceByDirective ruleId filename model
            in
            ( model, cmd )

        -- Export compliance sorted by node of a single rule to CSV
        ExportRuleComplianceByNode ruleId date ->
            let
                timeStr =
                    date |> Date.format "yyyy-MM-dd"

                filename =
                    "rudder_rule_" ++ ruleId.value ++ "_compliance_by_node_" ++ timeStr ++ ".csv"

                cmd =
                    getRuleComplianceByNode ruleId filename model
            in
            ( model, cmd )

        RuleComplianceCsvExported filename res ->
            case res of
                Ok content ->
                    ( model, File.Download.string filename "text/csv" content )

                Err err ->
                    processApiError "Export rule compliance" err model

        HistoryMessage eventLogsMsg ->
            case eventLogsMsg of
                GetEventLogs res ->
                    case res of
                        -- Update table data
                        Ok ( _, history ) ->
                            let
                                updatedTable =
                                    updateData history model.historyTable
                            in
                            ( { model | historyTable = updatedTable }, Cmd.none )

                        Err err ->
                            ( model, processEventLogsApiError "Getting event logs list" err errorNotification )

                CopyToClipboard s ->
                    ( model, copy s )


updateRulesCompliance : List RuleComplianceGlobal -> Model -> Model
updateRulesCompliance compliance model =
    { model | rulesCompliance = RulesCompliance (Dict.Extra.fromListBy (.id >> .value) compliance) }
        |> updateRulesTableData


{-| Recomputes the rules table when some data arrives every so often.
There can be partial loading due to the access to some "columns" being limited by user rights, see >> THE LOADING DATATYPE

The field categoryName is guaranteed to be available at the same time of rulesTree (Rule model could have it),
so it doesn't need a loading state.

Therefore, in addition to "absent", we need a specific "no rights" representation for each of these fields:

  - policy mode
  - compliance
  - changes

-}
updateRulesTableData : Model -> Model
updateRulesTableData model =
    let
        rulesList =
            getListRules model.rulesTree

        toRuleWithCompliance : Rule -> RuleWithCompliance
        toRuleWithCompliance rule =
            { id = rule.id
            , name = rule.name
            , policyMode =
                if rule.policyMode == "default" then
                    model.policyMode

                else
                    rule.policyMode
            , categoryId = rule.categoryId
            , categoryName = getCategoryName model rule.categoryId
            , status = rule.status
            , compliance = getRuleCompliance model rule.id
            , changes = countRecentChanges rule.id model.latest
            , tags = rule.tags
            , security = rule.security
            }

        data =
            List.map toRuleWithCompliance rulesList
    in
    { model | rulesTable = Rudder.Table.updateData data model.rulesTable }


updateRulesTableFilter : Model -> Model
updateRulesTableFilter model =
    let
        searchFieldRules r =
            [ r.id.value
            , r.name
            , r.categoryId
            , getCategoryName model r.categoryId
            ]

        predicate =
            Rudder.Filters.and
                -- Entry must match the search filter
                (\entry ->
                    entry
                        |> Rudder.Filters.applyString
                            (Rudder.Filters.substring model.ui.ruleFilters.treeFilters.filter)
                            (Rudder.Filters.byValues searchFieldRules)
                )
                -- Entry must contain all of the selected tags
                (\entry ->
                    List.all
                        (\filterTag -> List.member filterTag entry.tags)
                        model.ui.ruleFilters.treeFilters.tags
                )
    in
    { model | rulesTable = Rudder.Table.updateDataWithFilter predicate model.rulesTable }


handleOutMsg : Model -> Rudder.Table.Model RuleWithCompliance Msg -> Cmd Msg -> Maybe (OutMsg Msg) -> ( Model, Cmd Msg )
handleOutMsg model table tabMsg outMsgOpt =
    case outMsgOpt of
        Just (OnHtml parentMsg) ->
            let
                ( newModel, newMsg ) =
                    update parentMsg { model | rulesTable = table }
            in
            ( newModel, Cmd.batch [ newMsg, tabMsg ] )

        Just (CsvExportRequested csvExportType) ->
            ( model, Cmd.batch [ tabMsg, Task.perform (ExportCsvWithCurrentDate csvExportType) Date.today ] )

        _ ->
            ( { model | rulesTable = table }, tabMsg )


updateRuleComplianceDetails : RuleCompliance -> Model -> ( Model, Cmd msg )
updateRuleComplianceDetails res model =
    let
        setTabDetails tab =
            case tab of
                ComplianceTabNoRights ->
                    -- could not change mid-session
                    ComplianceTabNoRights

                _ ->
                    ComplianceTabDetails res ByDirective
    in
    ( model
        |> updateRuleDetailsComplianceTab setTabDetails
    , initTooltips ""
    )


processComplianceApiError : Error -> Model -> ( Model, Cmd Msg )
processComplianceApiError err ({ ui } as model) =
    case err of
        Http.BadStatus 401 ->
            ( { model | rulesCompliance = NoRulesComplianceRights, ui = { ui | loadingRules = False } }, Cmd.none )

        Http.BadStatus 403 ->
            ( { model | rulesCompliance = NoRulesComplianceRights, ui = { ui | loadingRules = False } }, Cmd.none )

        _ ->
            processApiError "getting compliance" err model


processComplianceDetailApiError : Error -> RuleId -> Model -> ( Model, Cmd Msg )
processComplianceDetailApiError err id ({ ui } as model) =
    case err of
        Http.BadStatus 401 ->
            ( { model | ui = { ui | loadingRules = False } } |> setRuleDetailsComplianceTab ComplianceTabNoRights, Cmd.none )

        Http.BadStatus 403 ->
            ( { model | ui = { ui | loadingRules = False } } |> setRuleDetailsComplianceTab ComplianceTabNoRights, Cmd.none )

        _ ->
            processApiError ("getting compliance details of rule " ++ id.value) err model


processApiError : String -> Error -> Model -> ( Model, Cmd Msg )
processApiError apiName err model =
    let
        modelUi =
            model.ui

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
    ( { model
        | mode =
            if model.mode == Loading then
                RuleTable

            else
                model.mode
        , ui = { modelUi | loadingRules = False, saving = False }
      }
    , errorNotification ("Error when " ++ apiName ++ ", details: \n" ++ message)
    )


getUrl : Model -> String
getUrl model =
    model.contextPath ++ "/secure/configurationManager/ruleManagement"


saveRuleModalState : RuleDetails -> ChangeRequestSettings -> Model -> ( Model, Cmd msg )
saveRuleModalState { originRule, rule } crSettings model =
    let
        creation =
            isNothing originRule

        action =
            if creation then
                "Create"

            else
                "Update"

        newCrSettings =
            { crSettings | changeRequestName = action ++ " Rule '" ++ rule.name ++ "'" }

        state =
            SaveAuditMsg creation rule originRule newCrSettings
    in
    ( model |> setModalState state |> setCrSettings newCrSettings, Cmd.none )


deleteRuleModalState : Rule -> ChangeRequestSettings -> Model -> ( Model, Cmd msg )
deleteRuleModalState rule crSettings model =
    let
        newCrSettings =
            { crSettings | changeRequestName = "Delete Rule '" ++ rule.name ++ "'" }

        state =
            DeletionValidation rule (Just newCrSettings)
    in
    ( model |> setModalState state |> setCrSettings newCrSettings, Cmd.none )


disableRuleModalState : Rule -> ChangeRequestSettings -> Model -> ( Model, Cmd msg )
disableRuleModalState rule crSettings model =
    let
        newCrSettings =
            { crSettings | changeRequestName = "Disable Rule '" ++ rule.name ++ "'" }

        state =
            DisableValidation rule (Just newCrSettings)
    in
    ( model |> setModalState state |> setCrSettings newCrSettings, Cmd.none )


enableRuleModalState : Rule -> ChangeRequestSettings -> Model -> ( Model, Cmd msg )
enableRuleModalState rule crSettings model =
    let
        newCrSettings =
            { crSettings | changeRequestName = "Enable Rule '" ++ rule.name ++ "'" }

        state =
            EnableValidation rule (Just newCrSettings)
    in
    ( model |> setModalState state |> setCrSettings newCrSettings, Cmd.none )


setModalState : ModalState -> Model -> Model
setModalState state ({ ui } as model) =
    { model | ui = { ui | modal = state } }


setCrSettings : ChangeRequestSettings -> Model -> Model
setCrSettings settings ({ ui } as model) =
    { model | ui = { ui | crSettings = Just settings } }


setRuleDetailsComplianceTab : ComplianceTab -> Model -> Model
setRuleDetailsComplianceTab value ({ mode } as model) =
    { model | mode = updateRuleForm (\d -> { d | tab = ComplianceTab value }) mode }


updateRuleDetailsComplianceTab : (ComplianceTab -> ComplianceTab) -> Model -> Model
updateRuleDetailsComplianceTab f ({ mode } as model) =
    let
        updateTab d =
            case d.tab of
                ComplianceTab tab ->
                    { d | tab = ComplianceTab (f tab) }

                _ ->
                    d
    in
    { model | mode = updateRuleForm updateTab mode }


updateRuleForm : (RuleDetails -> RuleDetails) -> Mode -> Mode
updateRuleForm f mode =
    case mode of
        RuleForm d ->
            RuleForm (f d)

        _ ->
            mode


crNotification : String -> String -> Cmd Msg
crNotification contextPath crId =
    let
        message =
            "Change request #" ++ crId ++ " successfully created."

        linkUrl =
            contextPath ++ "/secure/configurationManager/changes/changeRequest/" ++ crId

        linkTxt =
            "See details of change request #" ++ crId

        encodeToastInfo =
            object
                [ ( "message", string message )
                , ( "linkUrl", string linkUrl )
                , ( "linkTxt", string linkTxt )
                ]
    in
    linkSuccessNotification encodeToastInfo
