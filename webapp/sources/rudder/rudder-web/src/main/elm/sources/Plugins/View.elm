module Plugins.View exposing (..)

import Dict exposing (Dict)
import Html exposing (Html, a, b, button, code, dd, div, dl, dt, em, h1, h2, h3, i, input, label, li, p, pre, span, strong, text, ul)
import Html.Attributes exposing (attribute, autocomplete, checked, class, disabled, for, href, id, name, placeholder, style, target, title, type_, value)
import Html.Attributes.Extra exposing (role)
import Html.Events exposing (onCheck, onClick, onInput)
import List.Extra
import Maybe.Extra
import NaturalOrdering exposing (compareOn)
import Ordering
import Plugins.Action exposing (Action(..), PluginsAction(..), PluginsActionExplanation(..), actionText, explainDisallowedResult, installUpgradeCount, successPluginsFromExplanation)
import Plugins.ApiCalls exposing (..)
import Plugins.DataTypes exposing (..)
import Plugins.PluginData exposing (..)
import Plugins.Select exposing (Select(..), Selected, Selection(..), getSelection, isAllSelected, noSelected, selectedCount, selectedSet)
import Set exposing (Set)
import String.Extra
import Time exposing (Posix, Zone)
import Time.Extra exposing (Interval(..))
import Utils.DateUtils exposing (posixToDateString)


view : Model -> Html Msg
view model =
    div [ class "rudder-template" ]
        [ div [ class "one-col w-100" ]
            [ div [ class "main-header" ]
                [ div [ class "header-title d-flex justify-content-baseline" ]
                    (displayMainHeader model.ui.view model.license model.zone model.now model.ui.loading)
                ]
            , div [ class "one-col-main" ]
                [ div [ class "template-main" ]
                    [ div [ class "main-container" ]
                        [ div [ class "main-details pt-0" ]
                            (loadWithSpinner "spinner-border" model.ui.loading [ displayPluginsView (Dict.size model.plugins) model.ui.view.viewModel ])
                        ]
                    ]
                , displaySidePane model.ui.sidePaneView
                ]
            , displayModal model.ui model.plugins
            ]
        ]


checkOne : PluginId -> Bool -> Msg
checkOne id =
    CheckSelection
        << (\check ->
                if check then
                    SelectOne id

                else
                    UnselectOne id
           )


checkAll : Set PluginId -> Bool -> Msg
checkAll plugins =
    CheckSelection
        << (\check ->
                if check then
                    SelectAll plugins

                else
                    UnselectAll
           )


{-| PluginView is needed to display the error setting in the header, where it seems to be the most visible
-}
displayMainHeader : PluginsView -> Maybe LicenseGlobal -> Zone -> Posix -> Bool -> List (Html Msg)
displayMainHeader v license zone now loading =
    let
        onSettingError c =
            case c of
                CredentialsError ->
                    "There are credentials errors related to plugin management. Please refresh the list of plugins after you update your configuration credentials."

                ConfigurationError ->
                    "There are configuration errors related to plugin management. Please refresh the list of plugins after you update your configuration URL or check your access."

        settingError =
            pluginSettingsError v
                |> Maybe.map (onSettingError >> text)
                |> Maybe.withDefault (text "")
    in
    div [ class "d-flex flex-column" ]
        [ h1 []
            [ span [] [ text "Plugins and license" ]
            ]
        , div [ class "header-description" ]
            [ div [] [ text "Plugins can extend Rudder's base functionalities to add extra features. Click on a plugin to view its information, and learn how it can be used." ]
            , div [] [ text "Select plugins or entire categories with their dedicated checkbox in order to install, enable, disable, upgrade or uninstall them." ]
            ]
        , div [ class "text-danger" ] [ settingError ]
        ]
        :: (if loading then
                []

            else
                [ displayMainLicense license zone now ]
           )


displaySidePane : SidePaneView -> Html Msg
displaySidePane sidePaneView =
    case sidePaneView of
        SidePaneEmpty ->
            text ""

        SidePanePluginInfo plugin ->
            div [ class "template-sidebar sidebar-right col-methods" ]
                [ div
                    [ class "pane" ]
                    [ div
                        [ class "phead" ]
                        [ h2 [] [ text <| plugin.friendlyName ]
                        , button [ class "btn btn-default", onClick CloseSidePane ] [ span [ class "fa fa-times" ] [] ]
                        ]
                    , div [ class "sub" ]
                        [ pluginStatusBadge plugin True
                        , text <| pluginCategoryNameText plugin.category
                        ]
                    , div [ class "actions" ]
                        -- todo : available actions for this plugin ; up to 3 buttons (install/upgrade, enable/disable, uninstall)
                        []
                    , p [] [ text plugin.description ]
                    , dl
                        [ class "id-card" ]
                        [ dt [] [ text "ID" ]
                        , dd []
                            [ code [] [ text plugin.id ]
                            , span [ class "ms-1 copy ion ion-clipboard clipboard-icon" ] [] --todo onClick copy plugin name to clipboard
                            ]
                        , dt [] [ text "Version" ]
                        , dd [] [ text plugin.version ]
                        , dt [] [ text "Type" ]
                        , dd [] [ text <| pluginTypeText plugin.pluginType ]
                        , dt [] [ text "License" ]
                        , dd [] [] -- todo "valid until..."
                        , dt [] [ text "Documentation" ]
                        , dd [] [] -- todo documentation link
                        ]
                    ]
                ]


actionInstallUpgradeButton : PluginsActionExplanation -> Html Msg
actionInstallUpgradeButton x =
    let
        { install, upgrade } =
            installUpgradeCount x

        installText =
            text (actionText ActionInstall)
                :: (install
                        |> Maybe.map
                            (\count ->
                                [ em []
                                    [ text <| "(" ++ String.fromInt count ++ ")" ]
                                ]
                            )
                        |> Maybe.withDefault []
                   )

        upgradeText =
            text (actionText ActionUpgrade)
                :: (upgrade
                        |> Maybe.map
                            (\count ->
                                [ em []
                                    [ text <| "(" ++ String.fromInt count ++ ")" ]
                                ]
                            )
                        |> Maybe.withDefault []
                   )

        disabledAttrs =
            [ disabled (Maybe.Extra.isNothing install && Maybe.Extra.isNothing upgrade) ]
    in
    button
        ([ class "btn btn-default"
         , type_ "button"

         -- we need action to be Install, since the Upgrade is just a user point-of-view
         , onClick (SetModalState (OpenModal ModalInstallUpgrade x))
         ]
            ++ disabledAttrs
        )
        (i [ class "fa fa-plus-circle me-2" ] [] :: (installText ++ text " / " :: upgradeText))


displaySelectAll : Int -> PluginsViewModel -> List (Html Msg)
displaySelectAll totalCount { selected, plugins } =
    let
        pluginIds =
            plugins |> Dict.keys |> Set.fromList

        isSelectAll =
            not (isAllSelected selected pluginIds)

        selectText =
            [ text
                (if isSelectAll then
                    "Select all  "

                 else
                    "Unselect all "
                )
            , em []
                [ text <| "(" ++ String.fromInt (selectedCount selected) ++ "/" ++ String.fromInt totalCount ++ ")" ]
            ]

        disableButton =
            Set.isEmpty pluginIds && selected == noSelected
    in
    if disableButton then
        [ button [ class "btn btn-default", disabled True ]
            (input [ id "select-plugins", type_ "checkbox", class "me-2", checked False ] []
                :: selectText
            )
        ]

    else
        [ label [ class "btn btn-default", for "select-plugins" ]
            -- We need a clone checkbox because bootstrap checkbox button hides it
            (input [ id "clone-select-plugins", type_ "checkbox", class "me-2", checked (not isSelectAll), onCheck (checkAll pluginIds) ] []
                :: selectText
            )
        , input [ id "select-plugins", type_ "checkbox", class "btn-check", checked (not isSelectAll), onCheck (checkAll pluginIds) ] []
        ]


pluginTypeRadioButtons : Filters -> List (Html Msg)
pluginTypeRadioButtons filters =
    [ ( "All types", FilterByAllPluginType )
    , ( "Webapp", FilterByPluginType Webapp )
    , ( "Integration", FilterByPluginType Integration )
    ]
        |> List.indexedMap (radioButton "pluginType" filters.pluginType (\s -> UpdateFilters { filters | pluginType = s }))
        |> List.concat


installStatusRadioButtons : Filters -> List (Html Msg)
installStatusRadioButtons filters =
    [ ( "All status", FilterByAllInstallStatus )
    , ( "Enabled", FilterByInstallStatus (Installed Enabled) )
    , ( "Disabled", FilterByInstallStatus (Installed Disabled) )
    , ( "Uninstalled", FilterByInstallStatus Uninstalled )
    ]
        |> List.indexedMap
            (radioButton "installStatus" filters.installStatus (\s -> UpdateFilters { filters | installStatus = s }))
        |> List.concat


radioButton : String -> a -> (a -> Msg) -> Int -> ( String, a ) -> List (Html Msg)
radioButton groupName selected toMsg index ( labelText, value ) =
    let
        isChecked =
            selected == value

        inputId =
            groupName ++ String.fromInt index
    in
    [ input
        [ type_ "radio"
        , class "btn-check"
        , name groupName
        , id inputId
        , autocomplete False
        , checked isChecked
        , onClick (toMsg value)
        ]
        []
    , label [ class "btn btn-outline-dark", for inputId ] [ text labelText ]
    ]


displayActionButtons : PluginsViewModel -> List (Html Msg)
displayActionButtons { selected, installAction, uninstallAction, enableAction, disableAction } =
    [ actionInstallUpgradeButton ((\(PluginsAction { explanation }) -> explanation) installAction)
    , div [ class "dropdown header-buttons" ]
        [ button [ class "btn btn-default dropdown-toggle", attribute "data-bs-toggle" "dropdown", attribute "aria-expanded" "false" ]
            [ text "More actions"
            ]
        , ul [ class "dropdown-menu" ]
            [ li [] [ actionButton ActionUninstall selected uninstallAction ]
            , li [] [ actionButton ActionEnable selected enableAction ]
            , li [] [ actionButton ActionDisable selected disableAction ]
            ]
        ]
    ]


actionButton : Action -> Selected -> PluginsAction -> Html Msg
actionButton action selected (PluginsAction { successCount, isActionDisabled, explanation }) =
    let
        totalSelected =
            String.fromInt <| selectedCount selected

        onlyAllowedSelected =
            String.fromInt successCount

        byTotal =
            if onlyAllowedSelected == totalSelected then
                ""

            else
                "/" ++ totalSelected

        textWithCount =
            text (actionText action ++ " ")
                :: (if isActionDisabled then
                        []

                    else
                        [ em []
                            [ text <|
                                "("
                                    ++ onlyAllowedSelected
                                    ++ byTotal
                                    ++ ")"
                            ]
                        ]
                   )

        disabledAttrs =
            [ disabled isActionDisabled ]
    in
    button
        ([ class "dropdown-item"
         , type_ "button"
         , onClick (SetModalState (OpenModal (actionToModal action) explanation))
         ]
            ++ disabledAttrs
        )
        (actionIcon action :: textWithCount)


hiddenSelectionWarning : Selected -> Set PluginId -> List (Html Msg)
hiddenSelectionWarning selected plugins =
    let
        sel =
            selectedSet selected

        diff =
            Set.diff sel plugins

        countDiff =
            Set.size diff
    in
    if countDiff > 0 then
        [ em [ class "text-muted" ] [ i [ class "fa fa-info-circle me-2" ] [], text <| String.fromInt countDiff ++ " plugins are selected and hidden" ] ]

    else
        []


displayPluginsView : Int -> PluginsViewModel -> Html Msg
displayPluginsView totalPluginsCount pluginsModel =
    if totalPluginsCount == 0 then
        i [ class "text-secondary" ] [ text "There are no plugins available." ]

    else
        displayPluginsSection totalPluginsCount pluginsModel


displayPluginsSection : Int -> PluginsViewModel -> Html Msg
displayPluginsSection totalCount pluginsModel =
    let
        plugins =
            pluginsModel.plugins |> Dict.toList |> List.map Tuple.second |> List.sortWith pluginDefaultOrdering

        filters =
            pluginsModel.filters
    in
    div [ class "main-table" ]
        [ div [ class "table-container plugins-container my-0" ]
            {- plugins header block -}
            [ div [ class "dataTables_wrapper_top sticky-top table-filter plugins-actions" ]
                {- line with select all check box, filter, and action buttons -}
                [ div [ class "d-flex flex-wrap justify-content-between w-100" ]
                    [ div [ class "plugins-actions-filters d-flex flex-nowrap" ]
                        (div [ class "text-nowrap" ] (displaySelectAll totalCount pluginsModel)
                            :: [ div [ class "input-group input-group-sm" ]
                                    [ input
                                        [ class "form-control"
                                        , type_ "text"
                                        , value filters.search
                                        , placeholder "Filter..."
                                        , onInput
                                            (\s ->
                                                UpdateFilters { filters | search = s }
                                            )
                                        ]
                                        []
                                    ]
                               ]
                        )
                    , div [ class "plugins-actions-buttons gap-2" ]
                        (displayActionButtons pluginsModel)
                    ]
                , {- line with type filters and status filters -}
                  div [ class "d-flex flex-wrap justify-content-between w-100 my-1" ]
                    [ div [ class "plugins-actions-filters w-100" ]
                        [ div [ class "plugins-actions-filters-radio" ]
                            [ div [ class "input-group" ]
                                [ div [ class "btn-group btn-group-sm", attribute "role" "group", attribute "aria-label" "Plugin Type Filter" ]
                                    (pluginTypeRadioButtons filters)
                                ]
                            , div [ class "input-group" ]
                                [ div [ class "btn-group btn-group-sm", attribute "role" "group", attribute "aria-label" "Install Status Filter" ]
                                    (installStatusRadioButtons filters)
                                ]
                            ]
                        ]
                    ]
                , div [ class "plugins-actions-warning" ]
                    (hiddenSelectionWarning pluginsModel.selected (plugins |> List.map .id |> Set.fromList))
                ]
            , {- plugins block -}
              div [ class "plugins-list" ]
                (if List.isEmpty plugins then
                    [ div [ class "plugins-list callout-fade callout-warning text-warning" ]
                        [ i [ class "fa fa-exclamation-triangle me-2" ] []
                        , em [] [ text "No plugins match your filters." ]
                        ]
                    ]

                 else
                    categorizedPluginList pluginsModel plugins
                )
            ]
        ]


categorizedPluginList : PluginsViewModel -> List Plugin -> List (Html Msg)
categorizedPluginList pluginsModel plugins =
    let
        displayCategory : PluginCategoryName -> Html Msg
        displayCategory c =
            let
                pluginList =
                    plugins |> List.filter (\p -> p.category == c)

                count =
                    pluginList |> List.length |> String.fromInt

                installedCount =
                    pluginList
                        |> List.filter (\p -> p.installStatus == Installed Enabled)
                        |> List.length
                        |> (\i ->
                                if i > 0 then
                                    String.fromInt i ++ " installed"

                                else
                                    ""
                           )

                subcategories =
                    if c == SecurityBenchmarks then
                        displayCategory CISBenchmarks

                    else
                        text ""
            in
            div
                [ class "group" ]
                [ div
                    [ class "ghead" ]
                    [ span [ class "chev" ] [ text "▾" ]
                    , input [ class "gcb", type_ "checkbox" ] [] -- todo functional checkbox
                    , span [ class "gname" ]
                        [ text <| pluginCategoryNameText c
                        ]
                    , span [ class "count" ] [ text count ]
                    , span [ class "gsum" ] [ text installedCount ] --todo update available count in yellow color
                    ]
                , div
                    [ class "items" ]
                    (List.map (displayPlugin pluginsModel) pluginList ++ [ subcategories ])
                ]
    in
    [ displayCategory SecurityBenchmarks
    , displayCategory CISBenchmarks
    , displayCategory PatchManagement
    , displayCategory Enterprise
    , displayCategory ThirdPartyIntegrations
    ]


refreshLicenseBtn : Html Msg
refreshLicenseBtn =
    button
        [ class "btn btn-primary me-2", onClick (CallApi updateIndex) ]
        [ i [ class "fa fa-refresh me-1" ] []
        , text "Refresh plugins"
        ]


manageLicenseBtn : Html Msg
manageLicenseBtn =
    button [ class "btn btn-default" ] [ text "Manage license..." ]


displayGlobalLicense : Zone -> Posix -> LicenseGlobal -> Html Msg
displayGlobalLicense zone now license =
    let
        licensees =
            license.licensees |> Maybe.map (String.join ", ") |> Maybe.withDefault "-"

        -- license dates are compared and displayed as days in the user timezone
        dateOf =
            posixToDateString zone

        -- dates needs to be aggregated by date part of datetime
        aggregateDates : List DateCount -> List ( Posix, Int )
        aggregateDates dates =
            dates
                |> List.sortBy (.date >> dateOf)
                |> List.Extra.groupWhile (\x y -> dateOf (.date x) == dateOf (.date y))
                |> List.map (\( d, ns ) -> ( d.date, d.count + (List.map .count >> List.sum) ns ))

        isBeforeNow =
            Ordering.greaterThanBy (compareOn dateOf)

        isBeforeNextMonth zdt n =
            isBeforeNow zdt (Time.Extra.add Month 1 zone n)

        cls d =
            if isBeforeNow d now then
                ""

            else if isBeforeNextMonth d now then
                "text-warning"

            else
                "text-danger"

        displayPluginDates ends =
            List.intersperse (text ", ")
                (List.map (\( d, n ) -> span [ class <| cls d ++ " d-inline-block" ] [ text <| dateOf d ++ " (" ++ String.Extra.pluralize " plugin)" " plugins)" n ]) ends)

        validityPeriod =
            case ( license.startDate, license.endDates ) of
                ( Just start, Just ends ) ->
                    (text <| "from " ++ dateOf start ++ " to ") :: displayPluginDates (aggregateDates ends)

                _ ->
                    [ text "-" ]

        nbNodes =
            license.maxNodes |> Maybe.map String.fromInt |> Maybe.withDefault "Unlimited"
    in
    div []
        [ ul []
            [ li [ class "d-inline-block" ] [ span [ class "fw-normal" ] [ text "Licensee: " ], text licensees ]
            , li [ class "d-inline-block" ] [ span [ class "fw-normal" ] [ text "Allowed number of nodes: " ], text nbNodes ]
            ]
        , ul [ class "mt-2" ]
            [ li []
                [ refreshLicenseBtn
                , manageLicenseBtn
                ]
            ]
        ]


displaySettingError : String -> Maybe String -> Html Msg
displaySettingError message details =
    let
        seeDetailsBtnHtml =
            if Maybe.Extra.isJust details then
                a [ class "btn btn-default", attribute "data-bs-toggle" "collapse", href "#collapseSettingsError", role "button", attribute "aria-expanded" "false", attribute "aria-controls" "collapseSettingsError" ]
                    [ text "See details" ]

            else
                text ""

        detailsCollapseHtml =
            details
                |> Maybe.map
                    (\d ->
                        div [ class "collapse", id "collapseSettingsError" ] [ div [ class "card card-body" ] [ pre [ class "command-output" ] [ text d ] ] ]
                    )
                |> Maybe.withDefault (text "")
    in
    div [ class "callout-fade callout-warning overflow-scroll" ]
        [ p [] [ i [ class "fa fa-warning" ] [], text message ]
        , p []
            [ refreshLicenseBtn
            , manageLicenseBtn
            , seeDetailsBtnHtml
            ]
        , detailsCollapseHtml
        ]


displayMainLicense : Maybe LicenseGlobal -> Zone -> Posix -> Html Msg
displayMainLicense license zone now =
    let
        noLicense =
            displaySettingError "No license found. Please contact Rudder to obtain a license or configure your access" Nothing
    in
    case license of
        Nothing ->
            noLicense

        Just l ->
            if l == noGlobalLicense then
                noLicense

            else
                displayGlobalLicense zone now l


pluginStatusBadge : Plugin -> Bool -> Html Msg
pluginStatusBadge p addSpace =
    let
        spaceClass =
            if addSpace then
                " me-2"

            else
                ""
    in
    case ( p.installStatus, p.noLicense ) of
        ( Installed Disabled, _ ) ->
            span [ class ("st disabled" ++ spaceClass) ] [ text "Disabled" ]

        ( _, True ) ->
            span [ class ("st unavail" ++ spaceClass) ] [ text "No license" ]

        ( Installed Enabled, _ ) ->
            span [ class ("st installed" ++ spaceClass) ] [ text "Installed" ]

        ( Uninstalled, _ ) ->
            text ""


displayPlugin : PluginsViewModel -> Plugin -> Html Msg
displayPlugin pluginsModel p =
    let
        pluginCardBgClass =
            case ( p.installStatus, p.noLicense ) of
                ( Installed Disabled, _ ) ->
                    Just "disabled-row"

                ( _, True ) ->
                    Just "no-license-row"

                _ ->
                    Nothing

        checkbox =
            case getSelection p.id pluginsModel.selected of
                NotSelectable ->
                    [ input [ id p.id, type_ "checkbox", class "d-none", disabled True ] [], i [ class "fa fa-info-circle text-muted fs-5 mx-3" ] [] ]

                Selection b ->
                    [ input [ id p.id, type_ "checkbox", class "cb", checked b, onCheck (checkOne p.id) ] [] ]
    in
    div
        [ class <| "plugin-row " ++ Maybe.withDefault "" pluginCardBgClass
        , onClick (OpenSidePanePluginInfo p)
        ]
        (checkbox
            ++ [ div [ class "name" ]
                    [ b [] [ text p.friendlyName ]
                    , pluginStatusBadge p False
                    ]
               , div [ class "meta" ] [ text <| "v" ++ p.version ]
               ]
        )


pluginBadgeOld : Plugin -> List (Html msg)
pluginBadgeOld p =
    case ( p.installStatus, p.noLicense ) of
        ( Installed Disabled, _ ) ->
            [ div [ class "position-absolute top-0 start-0" ] [ span [ class "badge float-start" ] [ text "Disabled" ] ] ]

        ( _, True ) ->
            [ div [ class "position-absolute top-0 start-0" ] [ span [ class "badge float-start text-dark" ] [ i [ class "fa fa-info-circle me-1" ] [], text "No license" ] ] ]

        ( Installed Enabled, _ ) ->
            [ div [ class "position-absolute top-0 start-0" ] [ span [ class "badge float-start bg-success" ] [ text "Installed" ] ] ]

        ( Uninstalled, _ ) ->
            []


pluginCardBgClassOld : Plugin -> Maybe String
pluginCardBgClassOld p =
    case ( p.installStatus, p.noLicense ) of
        ( _, True ) ->
            Just "plugin-card-missing-license"

        ( Installed Disabled, _ ) ->
            Just "plugin-card-disabled"

        _ ->
            Nothing


pluginErrorCallouts : Plugin -> List (Html Msg)
pluginErrorCallouts { errors } =
    errors
        |> List.map
            (\e ->
                case e of
                    CalloutError message ->
                        div [ class "callout-fade callout-danger" ] [ i [ class "me-1 fa fa-warning" ] [], text message ]

                    CalloutWarning message ->
                        div [ class "callout-fade callout-warning" ] [ i [ class "me-1 fa fa-warning" ] [], text message ]
            )


pluginInputCheckOld : { a | id : PluginId } -> Selected -> List (Html Msg)
pluginInputCheckOld p selected =
    case getSelection p.id selected of
        NotSelectable ->
            [ input [ id p.id, type_ "checkbox", class "d-none", disabled True ] [], i [ class "fa fa-info-circle text-muted fs-5 mx-3" ] [] ]

        Selection b ->
            [ input [ id p.id, type_ "checkbox", class "mx-3", checked b, onCheck (checkOne p.id) ] [] ]


displayPluginOld : PluginsViewModel -> Plugin -> Html Msg
displayPluginOld pluginsModel p =
    div [ class <| "plugin-card card " ++ Maybe.withDefault "" (pluginCardBgClassOld p) ]
        [ div [ class "card-body" ]
            [ div [ class "form-check p-0 d-flex align-items-center" ]
                (pluginBadgeOld p
                    ++ pluginInputCheckOld p pluginsModel.selected
                    ++ [ label [ class "d-flex flex-column mx-4", for p.id ]
                            [ div [ class "d-flex align-items-baseline" ]
                                [ h3 [ class "plugin-title card-title" ]
                                    [ text p.description
                                    , a [ class "link-dark text-decoration-underline link-underline link-offset-2 link-underline-opacity-0 link-underline-opacity-100-hover", target "_blank", href p.docLink ] [ i [ class "plugin-doc-icon fa fa-book me-2" ] [] ]
                                    ]
                                ]
                            , div [ class "card-text" ]
                                -- [badge](Webapp) - ID: branding - v2.1.0
                                [ div [ class "plugin-technical-info" ]
                                    [ span [ class <| "badge badge-type plugin-" ++ (String.Extra.decapitalize <| pluginTypeText p.pluginType) ] [ text <| pluginTypeText p.pluginType ]
                                    , span [] [ text <| "ID: " ++ p.id ]
                                    , span [ class "plugin-version" ] [ text <| "v" ++ p.version ]
                                    ]
                                , Maybe.withDefault (text "") <|
                                    Maybe.map (div [ class "plugin-errors d-flex flex-column" ]) <|
                                        Maybe.Extra.filter (\l -> List.length l > 0) <|
                                            Just (pluginErrorCallouts p)
                                ]
                            ]
                       ]
                )
            ]
        ]


buildErrorModal : String -> ( String, String ) -> Html Msg
buildErrorModal title ( message, details ) =
    let
        seeDetailsBtnHtml =
            a
                [ class "btn btn-default", attribute "data-bs-toggle" "collapse", href "#collapseSettingsError", role "button", attribute "aria-expanded" "false", attribute "aria-controls" "collapseSettingsError" ]
                [ text "See details" ]

        detailsCollapseHtml =
            div [ class "collapse", id "collapseSettingsError" ] [ div [ class "card card-body" ] [ pre [ class "command-output" ] [ text details ] ] ]
    in
    div [ class "modal modal-plugins fade show", style "display" "block" ]
        [ div [ class "modal-backdrop fade show", onClick (SetModalState NoModal) ] []
        , div [ class "modal-dialog modal-dialog-scrollable" ]
            [ div [ class "modal-content" ]
                [ div [ class "modal-header" ]
                    [ h2 [ class "fs-5 modal-title" ] [ text title ]
                    , button [ type_ "button", class "btn-close", onClick (SetModalState NoModal) ] []
                    ]
                , div [ class "modal-body" ]
                    [ div [ class "callout-fade callout-danger overflow-scroll" ]
                        [ p [] [ i [ class "fa fa-warning" ] [], text message ]
                        , seeDetailsBtnHtml
                        , detailsCollapseHtml
                        ]
                    ]
                , div [ class "modal-footer" ]
                    [ button [ type_ "button", class "btn btn-default", onClick (SetModalState NoModal) ] [ text "Close" ]
                    ]
                ]
            ]
        ]


buildModal : Bool -> String -> Html Msg -> Msg -> Html Msg
buildModal loading title body saveAction =
    let
        submitButton =
            if loading then
                button [ type_ "button", class "btn btn-success", disabled True ]
                    [ text "Restarting..." ]

            else
                button [ type_ "button", class "btn btn-success", onClick saveAction ]
                    [ text "Confirm and restart" ]
    in
    div [ class "modal modal-plugins fade show", style "display" "block" ]
        [ div [ class "modal-backdrop fade show", onClick (SetModalState NoModal) ] []
        , div [ class "modal-dialog modal-dialog-scrollable" ]
            [ div [ class "modal-content" ]
                [ div [ class "modal-header" ]
                    [ h2 [ class "fs-5 modal-title" ] [ text title ]
                    , button [ type_ "button", class "btn-close", onClick (SetModalState NoModal) ] []
                    ]
                , div [ class "modal-body" ]
                    [ body
                    ]
                , div [ class "modal-footer" ]
                    [ button [ type_ "button", class "btn btn-default", onClick (SetModalState NoModal) ] [ text "Cancel" ]
                    , submitButton
                    ]
                ]
            ]
        ]


modalTitle : ModalAction -> String
modalTitle action =
    String.Extra.toSentenceCase (modalActionText action) ++ " plugins"


modalBody : ModalAction -> PluginsActionExplanation -> Dict PluginId Plugin -> Html Msg
modalBody action explanation allPlugins =
    let
        doAction act =
            String.Extra.decapitalize (modalActionText act)

        pastAction act =
            act
                ++ (if String.endsWith "e" act then
                        "d"

                    else
                        "ed"
                   )

        pluginListGroupItem p =
            li [ class "list-group-item" ]
                (case Dict.get p allPlugins of
                    Just { id, description } ->
                        [ text description
                        , text " "
                        , em [] [ text <| "(" ++ id ++ ")" ]
                        ]

                    Nothing ->
                        [ text p
                        ]
                )

        successHtml success =
            div [ class "callout-fade callout-success" ]
                [ ul [ class "list-group m-0" ] (success |> Set.toList |> List.map pluginListGroupItem)
                ]

        displaySuccess success actionText =
            [ p [] [ strong [] [ text "Rudder will restart" ], text <| " to " ++ actionText ++ " " ++ String.Extra.pluralize "plugin" "plugins" (Set.size success) ++ ":" ]
            , successHtml success
            ]

        displayError errors actionText =
            [ p [] [ strong [] [ text <| "The following plugins cannot be " ++ pastAction actionText ++ ": " ] ]
            , div [ class "callout-fade callout-warning plugin-action" ]
                (errors
                    |> List.map
                        (\( error, ps ) ->
                            div [ class "plugin-action-error" ]
                                [ div [ class "px-1 mb-1 fw-bolder" ] [ text <| explainDisallowedResult error ]
                                , ul [ class "list-group m-0" ] (ps |> Set.toList |> List.map pluginListGroupItem)
                                ]
                        )
                )
            ]

        actionInstallText =
            String.Extra.decapitalize (actionText ActionInstall)

        actionUpgradeText =
            String.Extra.decapitalize (actionText ActionUpgrade)

        errorInstallUpgradeText =
            "installed/upgrade"
    in
    case explanation of
        PluginsActionNoExplanation ->
            text ""

        PluginsActionExplainSuccess success ->
            div [] (displaySuccess success (doAction action))

        PluginsActionExplainErrors errors ->
            div [] (displayError errors (doAction action))

        PluginsActionExplainSuccessWarning { success, warning } ->
            div [] (displaySuccess success (doAction action) ++ displayError warning (doAction action))

        PluginsActionExplainInstall success ->
            div [] (displaySuccess success actionInstallText)

        PluginsActionExplainInstallWarning { install, warning } ->
            div [] (displaySuccess install actionInstallText ++ displayError warning actionInstallText)

        PluginsActionExplainUpgrade success ->
            div [] (displaySuccess success actionUpgradeText)

        PluginsActionExplainUpgradeWarning { upgrade, warning } ->
            div [] (displaySuccess upgrade actionUpgradeText ++ displayError warning errorInstallUpgradeText)

        PluginsActionExplainInstallUpgrade { install, upgrade } ->
            div [] (displaySuccess install actionInstallText ++ [ p [] [ text <| "and upgrade " ++ String.fromInt (Set.size upgrade) ++ " plugins :" ], successHtml upgrade ])

        PluginsActionExplainInstallUpgradeWarning { install, upgrade, warning } ->
            div [] (displaySuccess install actionInstallText ++ [ p [] [ text <| "and upgrade " ++ String.fromInt (Set.size upgrade) ++ " plugins :" ], successHtml upgrade ] ++ displayError warning errorInstallUpgradeText)


displayModal : UI -> Dict PluginId Plugin -> Html Msg
displayModal ({ loading } as v) allPlugins =
    case v.view.modalState of
        OpenModal action explanation ->
            buildModal loading (modalTitle action) (modalBody action explanation allPlugins) (RequestApi (actionRequestType action) (successPluginsFromExplanation explanation))

        ErrorModal action errDetails ->
            buildErrorModal (modalTitle action) errDetails

        NoModal ->
            text ""


actionIcon : Action -> Html Msg
actionIcon action =
    case action of
        ActionInstall ->
            i [ class "fa fa-plus-circle" ] []

        ActionUpgrade ->
            i [ class "fa fa-plus-circle" ] []

        ActionEnable ->
            i [ class "fa fa-check-circle" ] []

        ActionDisable ->
            i [ class "fa fa-ban" ] []

        ActionUninstall ->
            i [ class "fa fa-minus-circle" ] []


loadWithSpinner : String -> Bool -> List (Html Msg) -> List (Html Msg)
loadWithSpinner spinnerClass loading html =
    [ if loading then
        div [ class <| "d-flex justify-content-center fade show" ]
            [ div [ class spinnerClass, role "status" ]
                [ span [ class "visually-hidden" ] [ text "Loading..." ] ]
            ]

      else
        text ""
    , div
        [ class <|
            "fade "
                ++ (if loading then
                        ""

                    else
                        "show"
                   )
        ]
        html
    ]
