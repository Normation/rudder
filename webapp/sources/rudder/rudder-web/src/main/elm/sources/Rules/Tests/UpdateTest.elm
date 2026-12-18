module Rules.Tests.UpdateTest exposing (suite)

import Compliance.DataTypes exposing (ComplianceDetails)
import Dict
import Expect
import Http
import Rudder.Table exposing (getRows)
import Rules exposing (defaultRulesUI, processComplianceApiError, processComplianceDetailApiError, update, updateRuleComplianceDetails, updateRulesCompliance)
import Rules.DataTypes exposing (..)
import Rules.Init exposing (init)
import Rules.ViewUtils exposing (countRecentChanges, getRuleCompliance)
import Test exposing (Test, describe, test)
import Ui.Datatable exposing (Category, SubCategories(..))



--
-- fixtures --
--


ruleId : RuleId
ruleId =
    { value = "rule-id" }


rule : Rule
rule =
    { id = ruleId
    , name = "rule name"
    , categoryId = "category-id"
    , description = ""
    , documentation = ""
    , enabled = True
    , isSystem = False
    , directives = []
    , targets = []
    , policyMode = ""
    , status = RuleStatus "" Nothing
    , tags = []
    , changeRequestId = Nothing
    , security = Nothing
    }


model : Model
model =
    init
        { contextPath = ""
        , hasWriteRights = True
        , canReadChangeRequest = False
        , canReadChangeLogs = False
        , timeZone = "UTC"
        }
        |> Tuple.first


modelWithRule : Model
modelWithRule =
    { model | rulesTree = Category "" "" "" (SubCategories []) [ rule ] }


ruleFormModel : TabMenu -> Model
ruleFormModel tab =
    { model | mode = RuleForm (RuleDetails Nothing rule tab defaultRulesUI Nothing Nothing []) }


complianceDetails : ComplianceDetails
complianceDetails =
    { successNotApplicable = Nothing
    , successAlreadyOK = Nothing
    , successRepaired = Nothing
    , error = Nothing
    , auditCompliant = Nothing
    , auditNonCompliant = Nothing
    , auditError = Nothing
    , auditNotApplicable = Nothing
    , unexpectedUnknownComponent = Nothing
    , unexpectedMissingComponent = Nothing
    , noReport = Nothing
    , reportsDisabled = Nothing
    , applying = Nothing
    , badPolicyMode = Nothing
    }


ruleComplianceGlobal : RuleComplianceGlobal
ruleComplianceGlobal =
    { id = ruleId
    , compliance = 100
    , complianceDetails = complianceDetails
    }


ruleCompliance : RuleCompliance
ruleCompliance =
    { ruleId = ruleId
    , mode = ""
    , compliance = 100
    , complianceDetails = complianceDetails
    , directives = []
    , nodes = []
    }


complianceTab : Model -> Maybe TabMenu
complianceTab { mode } =
    case mode of
        RuleForm details ->
            Just details.tab

        _ ->
            Nothing



--
-- test suites
--


suite : Test
suite =
    describe "Rules"
        [ describe "getRuleCompliance"
            [ test "returns the rule compliance when the rule compliance is loaded" <|
                \_ ->
                    getRuleCompliance { model | rulesCompliance = RulesCompliance (Dict.fromList [ ( "rule-id", ruleComplianceGlobal ) ]) } ruleId
                        |> Expect.equal (RuleTableCompliance ruleComplianceGlobal)
            , test "returns no cmpliance when the rule is not in the loaded compliance" <|
                \_ ->
                    getRuleCompliance { model | rulesCompliance = RulesCompliance Dict.empty } ruleId
                        |> Expect.equal NoRuleTableCompliance
            , test "returns no rights when the user has no rights on compliance" <|
                \_ ->
                    getRuleCompliance { model | rulesCompliance = NoRulesComplianceRights } ruleId
                        |> Expect.equal NoRuleTableComplianceRights
            , test "returns no compliance when it is not available" <|
                \_ ->
                    getRuleCompliance { model | rulesCompliance = NoRulesCompliance } ruleId
                        |> Expect.equal NoRuleTableCompliance
            ]
        , describe "countRecentChanges"
            [ test "returns Nothing when the latest changes are not loaded" <|
                \_ ->
                    countRecentChanges ruleId Nothing
                        |> Expect.equal Nothing
            , test "returns Nothing when the rule has no recent changes" <|
                \_ ->
                    Just { interval = Nothing, changes = Dict.fromList [ ( "other-rule", 2 ) ] }
                        |> countRecentChanges ruleId
                        |> Expect.equal Nothing
            , test "returns the number of recent changes of the rule" <|
                \_ ->
                    Just { interval = Nothing, changes = Dict.fromList [ ( "rule-id", 0 ) ] }
                        |> countRecentChanges ruleId
                        |> Expect.equal (Just 0)
            ]
        , describe "update"
            [ describe "updateRulesCompliance"
                [ test "updates the model compliance with the given rules compliance" <|
                    \_ ->
                        updateRulesCompliance [ ruleComplianceGlobal ] model
                            |> .rulesCompliance
                            |> Expect.equal (RulesCompliance (Dict.fromList [ ( "rule-id", ruleComplianceGlobal ) ]))
                , test "updates the rules table with the compliance of each rule" <|
                    \_ ->
                        updateRulesCompliance [ ruleComplianceGlobal ] modelWithRule
                            |> .rulesTable
                            |> getRows
                            |> List.map (\r -> ( r.id, r.compliance ))
                            |> Expect.equalLists [ ( ruleId, RuleTableCompliance ruleComplianceGlobal ) ]
                ]
            , describe "processComplianceApiError"
                [ test "sets the rules compliance to no rights on 401" <|
                    \_ ->
                        processComplianceApiError (Http.BadStatus 401) model
                            |> Tuple.first
                            |> .rulesCompliance
                            |> Expect.equal NoRulesComplianceRights
                , test "sets the rules compliance to no rights on 403" <|
                    \_ ->
                        processComplianceApiError (Http.BadStatus 403) model
                            |> Tuple.first
                            |> .rulesCompliance
                            |> Expect.equal NoRulesComplianceRights
                , test "stops the loading on no rights errors" <|
                    \_ ->
                        let
                            { ui } =
                                model
                        in
                        processComplianceApiError (Http.BadStatus 403) { model | ui = { ui | loadingRules = True } }
                            |> Tuple.first
                            |> .ui
                            |> .loadingRules
                            |> Expect.equal False
                , test "keeps the rules compliance on other errors" <|
                    \_ ->
                        processComplianceApiError (Http.BadStatus 500) model
                            |> Tuple.first
                            |> .rulesCompliance
                            |> Expect.equal NoRulesCompliance
                ]
            , describe "processComplianceDetailApiError"
                [ test "sets the compliance tab to no rights on 401" <|
                    \_ ->
                        processComplianceDetailApiError (Http.BadStatus 401) ruleId (ruleFormModel (ComplianceTab ComplianceTabLoading))
                            |> Tuple.first
                            |> complianceTab
                            |> Expect.equal (Just (ComplianceTab ComplianceTabNoRights))
                , test "sets the compliance tab to no rights on 403" <|
                    \_ ->
                        processComplianceDetailApiError (Http.BadStatus 403) ruleId (ruleFormModel (ComplianceTab ComplianceTabLoading))
                            |> Tuple.first
                            |> complianceTab
                            |> Expect.equal (Just (ComplianceTab ComplianceTabNoRights))
                , test "keeps the compliance tab on other errors" <|
                    \_ ->
                        processComplianceDetailApiError (Http.BadStatus 500) ruleId (ruleFormModel (ComplianceTab ComplianceTabLoading))
                            |> Tuple.first
                            |> complianceTab
                            |> Expect.equal (Just (ComplianceTab ComplianceTabLoading))
                ]
            , describe "updateRuleComplianceDetails"
                [ test "sets the compliance tab with the rule compliance" <|
                    \_ ->
                        updateRuleComplianceDetails ruleCompliance (ruleFormModel (ComplianceTab ComplianceTabLoading))
                            |> Tuple.first
                            |> complianceTab
                            |> Expect.equal (Just (ComplianceTab (ComplianceTabDetails ruleCompliance ByDirective)))
                , test "keeps the no rights tab when the user has no rights" <|
                    \_ ->
                        updateRuleComplianceDetails ruleCompliance (ruleFormModel (ComplianceTab ComplianceTabNoRights))
                            |> Tuple.first
                            |> complianceTab
                            |> Expect.equal (Just (ComplianceTab ComplianceTabNoRights))
                ]
            , describe "SetComplianceTab"
                [ test "always sets the compliance tab to loading" <|
                    \_ ->
                        let
                            details =
                                RuleDetails Nothing rule (ComplianceTab (ComplianceTabDetails ruleCompliance ByDirective)) defaultRulesUI Nothing Nothing []
                        in
                        update (SetComplianceTab details) (ruleFormModel (ComplianceTab (ComplianceTabDetails ruleCompliance ByDirective)))
                            |> Tuple.first
                            |> complianceTab
                            |> Expect.equal (Just (ComplianceTab ComplianceTabLoading))
                ]
            ]
        ]
