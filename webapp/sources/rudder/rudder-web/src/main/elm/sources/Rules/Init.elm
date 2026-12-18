module Rules.Init exposing (..)

import Compliance.Html exposing (buildComplianceBar)
import Compliance.Utils exposing (defaultComplianceFilter)
import Dict
import EventLogs.DataTypes exposing (ContextPath(..), EventLog, Search)
import EventLogs.Table exposing (initTable)
import Html exposing (Html, div, i, span, text)
import Html.Attributes exposing (attribute, class, title)
import Html.Events exposing (onClick)
import List.Nonempty as NonEmptyList
import Maybe.Extra
import Ordering exposing (Ordering)
import Round
import Rudder.Table exposing (Column, ColumnName(..), FilterOptionsType(..), buildConfig, buildCustomizations, buildOptions)
import Rules.ApiCalls exposing (..)
import Rules.DataTypes exposing (..)
import Rules.ViewUtils exposing (badgePolicyModeNoGlobal, buildTagsTree)
import Tenants.SecurityTag exposing (badgeSecurityTags)
import Time exposing (Zone)
import TimeZone
import Ui.Datatable exposing (Category, SubCategories(..), defaultTableFilters)
import Utils.TooltipUtils exposing (buildTooltipContent)


init :
    { contextPath : String
    , hasWriteRights : Bool
    , canReadChangeRequest : Bool
    , canReadChangeLogs : Bool
    , timeZone : String
    }
    -> ( Model, Cmd Msg )
init flags =
    let
        initCategory =
            Category "" "" "" (SubCategories []) []

        initFilters =
            Filters (defaultTableFilters Name) (TreeFilters "" [] (Tag "" "") [])

        initUI =
            UI initFilters initFilters initFilters defaultComplianceFilter NoModal flags.hasWriteRights flags.canReadChangeRequest True False False Nothing

        exportCsvOptions =
            buildOptions.newOptions
                |> buildOptions.withCsvExport
                    { entryToStringList = entryToStringList }
                >> .csvExport

        initTimeZone =
            Dict.get flags.timeZone TimeZone.zones
                |> Maybe.withDefault (\() -> Time.utc)

        zone =
            initTimeZone ()

        initModel =
            { contextPath = flags.contextPath
            , mode = Loading
            , policyMode = ""
            , rulesTree = initCategory
            , groupsTree = initCategory
            , techniquesTree = initCategory
            , rulesCompliance = NoRulesCompliance
            , changes = Dict.empty
            , latest = Nothing
            , intervals = Nothing
            , directives = Dict.empty
            , nodes = Dict.empty
            , ui = initUI
            , rulesTable = initTable
            , csvExportOptions = exportCsvOptions
            , historyTable = EventLogs.Table.initTable flags.canReadChangeLogs (ContextPath flags.contextPath) zone
            , zone = zone
            }

        listCRActions =
            if flags.canReadChangeRequest then
                [ getCrSettingsEnableCr initModel
                , getCrSettingsEnabledMsg initModel
                , getCrSettingsMandatoryMsg initModel
                , getCrSettingsChangeMsgPrompt initModel
                ]

            else
                []

        listInitActions =
            [ getPolicyMode initModel
            , getNodesList initModel
            , getRulesCompliance initModel
            , getGroupsTree initModel
            , getTechniquesTree initModel
            , getRulesTree initModel
            , getChangesInterval initModel
            , getLatestChanges initModel
            , getRuleChanges initModel
            ]
    in
    ( initModel
    , Cmd.batch (listInitActions ++ listCRActions)
    )


initTable : Rudder.Table.Model RuleWithCompliance Msg
initTable =
    let
        customizations =
            buildCustomizations.newCustomizations
                |> buildCustomizations.withTableContainerAttrs [ class "table-container" ]
                |> buildCustomizations.withTableAttrs [ class "no-footer dataTable" ]
                |> buildCustomizations.withTrAttrs (\rule -> [ onClick (OpenRuleDetails rule.id True) ])

        options =
            buildOptions.newOptions
                |> buildOptions.withCustomizations customizations
                |> buildOptions.withCsvExportHtml
                    { entryToStringList = entryToStringList, html = text "" }

        columns : NonEmptyList.Nonempty (Column RuleWithCompliance Msg)
        columns =
            NonEmptyList.Nonempty
                { name = ColumnName "Name"
                , renderHtml =
                    \rule ->
                        div []
                            [ badgePolicyModeNoGlobal rule.policyMode
                            , text rule.name
                            , buildTagsTree rule.tags
                            , badgeSecurityTags rule.security
                            ]
                , ordering = Ordering.byField (.name >> String.toLower)
                }
                [ { name = ColumnName "Category"
                  , renderHtml = .categoryName >> text
                  , ordering = Ordering.byField (.categoryName >> String.toLower)
                  }
                , { name = ColumnName "Status"
                  , renderHtml =
                        .status
                            >> (\s ->
                                    let
                                        status =
                                            text s.value
                                    in
                                    case s.details of
                                        Just ms ->
                                            span
                                                [ class "disabled"
                                                , attribute "data-bs-toggle" "tooltip"
                                                , attribute "data-bs-placement" "top"
                                                , title (buildTooltipContent "Reason(s)" ms)
                                                ]
                                                [ status, i [ class "fa fa-info-circle" ] [] ]

                                        Nothing ->
                                            span [] [ status ]
                               )
                  , ordering = Ordering.byField (.status >> .value >> String.toLower)
                  }
                , { name = ColumnName "Compliance"
                  , renderHtml =
                        \rule ->
                            case rule.compliance of
                                RuleTableCompliance co ->
                                    buildComplianceBar defaultComplianceFilter co.complianceDetails

                                NoRuleTableCompliance ->
                                    div [ class "skeleton-loading" ] [ span [] [] ]

                                NoRuleTableComplianceRights ->
                                    text "No rights"
                  , ordering = Ordering.byField (.compliance >> complianceToString >> String.toLower)
                  }
                , { name = ColumnName "Changes"
                  , renderHtml = .changes >> Maybe.Extra.unwrap "-" String.fromFloat >> text
                  , ordering = Ordering.byField (.changes >> Maybe.Extra.unwrap "-" String.fromFloat)
                  }
                ]

        config =
            buildConfig.newConfig columns |> buildConfig.withOptions options
    in
    Rudder.Table.init config []


complianceToString : RuleTableCompliance -> String
complianceToString compliance =
    case compliance of
        RuleTableCompliance co ->
            Round.round 2 co.compliance ++ "%"

        NoRuleTableCompliance ->
            "No report"

        NoRuleTableComplianceRights ->
            "No rights"


entryToStringList : RuleWithCompliance -> List String
entryToStringList r =
    [ r.name
    , r.categoryName
    , r.status |> (\{ value, details } -> value ++ (details |> Maybe.map (\det -> ": " ++ det) |> Maybe.withDefault ""))
    , r.compliance |> complianceToString
    , r.changes |> Maybe.Extra.unwrap "No rights" String.fromFloat
    ]
