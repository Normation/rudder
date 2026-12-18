module Rules.Tests.UpdateTest exposing (suite)

import Compliance.DataTypes exposing (ComplianceDetails)
import Dict
import Expect
import Http
import Rules exposing (defaultRulesUI, processComplianceApiError, processComplianceDetailApiError, update)
import Rules.DataTypes exposing (..)
import Rules.Init exposing (init)
import Rules.ViewUtils exposing (getRuleCompliance)
import Test exposing (Test, describe, test)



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
    }


model : Model
model =
    init { contextPath = "", hasWriteRights = True, canReadChanqeRequest = False }
        |> Tuple.first


ruleFormModel : RuleDetailsCompliance -> Model
ruleFormModel compliance =
    { model | mode = RuleForm (RuleDetails Nothing rule Directives defaultRulesUI Nothing Nothing compliance []) }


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


detailsCompliance : Model -> Maybe RuleDetailsCompliance
detailsCompliance { mode } =
    case mode of
        RuleForm details ->
            Just details.compliance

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
            , test "returns no compliance when the rule is not in the loaded compliance" <|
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
            [ test "sets the rule details compliance to no rights on 401" <|
                \_ ->
                    processComplianceDetailApiError (Http.BadStatus 401) ruleId (ruleFormModel NoRuleDetailsCompliance)
                        |> Tuple.first
                        |> detailsCompliance
                        |> Expect.equal (Just NoRuleDetailsComplianceRights)
            , test "sets the rule details compliance to no rights on 403" <|
                \_ ->
                    processComplianceDetailApiError (Http.BadStatus 403) ruleId (ruleFormModel NoRuleDetailsCompliance)
                        |> Tuple.first
                        |> detailsCompliance
                        |> Expect.equal (Just NoRuleDetailsComplianceRights)
            , test "keeps the rule details compliance on other errors" <|
                \_ ->
                    processComplianceDetailApiError (Http.BadStatus 500) ruleId (ruleFormModel NoRuleDetailsCompliance)
                        |> Tuple.first
                        |> detailsCompliance
                        |> Expect.equal (Just NoRuleDetailsCompliance)
            ]
        , describe "GetRuleComplianceResult"
            [ test "sets the rule details compliance with the rule compliance" <|
                \_ ->
                    update (GetRuleComplianceResult ruleId (Ok ruleCompliance)) (ruleFormModel NoRuleDetailsCompliance)
                        |> Tuple.first
                        |> detailsCompliance
                        |> Expect.equal (Just (RuleDetailsCompliance ruleCompliance))
            , test "sets the rule details compliance to no rights on 403" <|
                \_ ->
                    update (GetRuleComplianceResult ruleId (Err (Http.BadStatus 403))) (ruleFormModel NoRuleDetailsCompliance)
                        |> Tuple.first
                        |> detailsCompliance
                        |> Expect.equal (Just NoRuleDetailsComplianceRights)
            ]
        , describe "GetRulesComplianceResult"
            [ test "shows no rights for every rule on 403" <|
                \_ ->
                    update (GetRulesComplianceResult (Err (Http.BadStatus 403))) model
                        |> Tuple.first
                        |> (\m -> getRuleCompliance m ruleId)
                        |> Expect.equal NoRuleTableComplianceRights
            ]
        ]
