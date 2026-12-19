module Editor.DataTypes exposing (..)

import Bytes exposing (Bytes)
import Dict exposing (Dict)
import Dom.DragDrop as DragDrop
import Editor.MethodConditions exposing (..)
import Either exposing (Either)
import EventLogs.DataTypes exposing (EventLog, EventLogsMsg)
import File exposing (File)
import Http exposing (Error)
import Http.Detailed
import Regex
import Rudder.Table
import Time exposing (Posix)



--
-- All our data types
--


type alias TechniqueId =
    { value : String }


type alias MethodId =
    { value : String }


type alias CallId =
    { value : String }


type alias ParameterId =
    { value : String }


type alias DraftId =
    { value : String }


type alias Draft =
    { technique : Technique, origin : Maybe Technique, id : DraftId, date : Posix }


type AgentValue
    = Value String
    | Variable (List AgentValue)


type alias DirectiveId =
    { value : String }


type alias Directive =
    { id : DirectiveId
    , displayName : String
    , shortDescription : String
    , longDescription : String
    , techniqueName : String
    , techniqueVersion : String

    --, parameters :
    , priority : Int
    , enabled : Bool
    , system : Bool
    , policyMode : PolicyMode

    --, tags : List (String,String)
    }


getDirectivesBaseOnTechnique : TechniqueId -> List Directive -> List Directive
getDirectivesBaseOnTechnique techniqueId directives =
    List.filter (\d -> d.techniqueName == techniqueId.value) directives


type alias Constraint =
    { allowEmpty : Maybe Bool
    , allowWhiteSpace : Maybe Bool
    , maxLength : Maybe Int
    , minLength : Maybe Int
    , matchRegex : Maybe String
    , notMatchRegex : Maybe String
    , select : Maybe (List SelectOption)
    }


type alias SelectOption =
    { value : String
    , name : Maybe String
    }


defaultConstraint =
    Constraint Nothing Nothing Nothing Nothing Nothing Nothing Nothing


type alias MethodParameter =
    { name : ParameterId
    , description : String
    , type_ : String
    , constraints : Constraint
    }


type Agent
    = Cfengine
    | Dsc


type alias Method =
    { id : MethodId
    , name : String
    , description : String
    , classPrefix : String
    , classParameter : ParameterId
    , agentSupport : List Agent
    , parameters : List MethodParameter
    , documentation : Maybe String
    , deprecated : Maybe String
    , rename : Maybe String
    }


type alias CompilationOutput =
    { compiler : String
    , resultCode : Int
    , msg : String
    , stdout : String
    , stderr : String
    }


type alias TechniqueError =
    { id : TechniqueId
    , version : String
    , category : String
    , content : String
    , errorMsg : String
    , errorPath : String
    }


type alias Technique =
    { id : TechniqueId
    , version : String
    , name : String
    , description : String
    , documentation : String
    , category : String
    , elems : List MethodElem
    , parameters : List TechniqueParameter
    , resources : List Resource
    , tags : List ( String, String )
    , output : Maybe CompilationOutput
    }


type alias TreeTechnique =
    { id : TechniqueId
    , version : String
    , name : String
    , category : String
    , elems : List MethodElem
    }


type MethodElem
    = Call (Maybe CallId) MethodCall
    | Block (Maybe CallId) MethodBlock


type WorstReportKind
    = WorstReportWeightedOne
    | WorstReportWeightedSum
    | FocusWorst


type ReportingLogic
    = WorstReport WorstReportKind
    | WeightedReport
    | FocusReport String


type PolicyMode
    = Audit
    | Enforce
    | Default


type alias MethodBlock =
    { id : CallId
    , component : String
    , condition : Condition
    , reportingLogic : ReportingLogic
    , calls : List MethodElem
    , policyMode : Maybe PolicyMode
    , foreachName : Maybe String
    , foreach : Maybe (List (Dict String String))
    }


type alias MethodCall =
    { id : CallId
    , methodName : MethodId
    , parameters : List CallParameter
    , condition : Condition
    , component : String
    , disableReporting : Bool
    , policyMode : Maybe PolicyMode
    , foreachName : Maybe String
    , foreach : Maybe (List (Dict String String))
    }


type alias NewForeach =
    { foreachName : String
    , foreachKeys : List String
    , newKey : String
    , newItem : Dict String String
    }


type alias ForeachUI =
    { editName : Bool
    , editKeys : Bool
    , newForeach : NewForeach
    }


type alias CallParameter =
    { id : ParameterId
    , value : List AgentValue
    }


type ParameterType
    = StringParameter
    | SelectParameter (List String)


type alias TechniqueParameter =
    { id : ParameterId
    , name : String
    , description : Maybe String
    , documentation : Maybe String
    , mayBeEmpty : Bool
    , constraints : Constraint
    }


type alias TechniqueCategory =
    { id : String
    , name : String
    , description : String
    , path : String
    , subCategories : SubCategories
    }


type SubCategories
    = SubCategories (List TechniqueCategory)


getSubElems : TechniqueCategory -> List TechniqueCategory
getSubElems cat =
    case cat.subCategories of
        SubCategories subs ->
            subs


{-| User technique category: the only part of the library a user can reorganize.
-}
userTechniquesPath : String
userTechniquesPath =
    "ncf_techniques"


{-| `ncf_techniques` + anything under it
-}
isUserCategoryPath : String -> Bool
isUserCategoryPath path =
    path == userTechniquesPath || String.startsWith (userTechniquesPath ++ "/") path


{-| What can be done with a category, which its place in the library decides.
-}
type CategoryKind
    = StandardCategory -- provided by Rudder, read only
    | UserTechniquesRoot -- `ncf_techniques`: can be renamed, and hold new sub-categories
    | UserCategory -- created by a user: can be renamed and deleted


categoryKind : TechniqueCategory -> CategoryKind
categoryKind category =
    if category.path == userTechniquesPath then
        UserTechniquesRoot

    else if isUserCategoryPath category.path then
        UserCategory

    else
        StandardCategory


{-| The target category for a new technique (new, clone, draft migrated between Rudder version).
This actually only change behavior for old cases, when user technique were created anywhere.
-}
creationCategory : String -> String
creationCategory path =
    if isUserCategoryPath path then
        path

    else
        userTechniquesPath


{-| Technique filter is not always used (search case)
-}
type TreeFiltering
    = Filtered
    | Unfiltered


treeFiltering : TreeFilters -> TreeFiltering
treeFiltering filters =
    if String.isEmpty (String.trim filters.filter) then
        Unfiltered

    else
        Filtered


{-| What categories should be shown (see: <https://issues.rudder.io/issues/29901>):

  - "User Techniques" and all its subcategories,
  - a category from the technique lib that holds an user technique (broken or not), recursively.

-}
visibleCategories : TreeFiltering -> List TreeTechnique -> TechniqueCategory -> Maybe TechniqueCategory
visibleCategories filtering techniques category =
    let
        visibleSubCategories =
            List.filterMap (visibleCategories filtering techniques) (getSubElems category)

        holdsTechnique =
            List.any (.category >> (==) category.path) techniques

        alwaysShown =
            filtering == Unfiltered && categoryKind category /= StandardCategory
    in
    if List.isEmpty visibleSubCategories && not holdsTechnique && not alwaysShown then
        Nothing

    else
        Just { category | subCategories = SubCategories visibleSubCategories }


{-| Category ID, derived from the name. The server is authoritative, this only shows the user
what the ID will be. Keep in sync with `TechniqueCategoryDirName` on the Scala side.
-}
categoryDirName : String -> String
categoryDirName displayName =
    let
        replace pattern replacement s =
            case Regex.fromString pattern of
                Just re ->
                    Regex.replace re (always replacement) s

                Nothing ->
                    s
    in
    displayName
        |> String.toLower
        |> replace "[^a-z0-9_-]" "_"
        |> replace "_+" "_"
        |> String.left 255
        |> replace "^[._]+" ""
        |> replace "[._]+$" ""


allCategories t =
    let
        subElems =
            case t.subCategories of
                SubCategories l ->
                    List.concatMap allCategories l
    in
    t :: subElems


allCategorieswithoutRoot m =
    let
        subElems =
            case m.categories.subCategories of
                SubCategories l ->
                    List.concatMap allCategories l
    in
    subElems


type TechniqueState
    = Creation TechniqueId
    | Edit Technique
    | Clone Technique (Maybe TechniqueId) TechniqueId


type alias TechniqueCheckState =
    { id : TechniqueId
    , name : String
    }


type alias DeletionTechnique =
    { id : TechniqueId
    , name : String
    , version : String
    }


{-| A category is edited either as itself, or as a sub-category to create under it.
-}
type CategoryState
    = EditCategory TechniqueCategory
    | NewSubCategory TechniqueCategory


type alias CategoryForm =
    { state : CategoryState
    , name : String
    , description : String
    , saving : Bool
    }


{-| The sub-categories that go away with the deleted one, to tell the user what they lose.
-}
type alias DeletionCategory =
    { path : String
    , name : String
    , subCategories : List String
    }


type ModalState
    = DeletionValidation DeletionTechnique
    | CategoryDeletionValidation DeletionCategory


categoryFormOf : CategoryState -> CategoryForm
categoryFormOf state =
    case state of
        EditCategory category ->
            CategoryForm state category.name category.description False

        NewSubCategory _ ->
            CategoryForm state "" "" False


{-| The edited category, or the parent of the one to create.
-}
categoryFormParent : CategoryState -> TechniqueCategory
categoryFormParent state =
    case state of
        EditCategory category ->
            category

        NewSubCategory parent ->
            parent


type DragElement
    = NewMethod Method
    | NewBlock
    | Move MethodElem


type DropElement
    = StartList
    | AfterElem (Maybe CallId) MethodElem
    | InBlock MethodBlock


type alias Model =
    { techniques : List Technique
    , errors : List TechniqueError
    , methods : Dict String Method
    , categories : TechniqueCategory
    , drafts : Dict String Draft
    , directives : List Directive
    , mode : Mode
    , contextPath : String
    , techniqueFilter : TreeFilters
    , methodsUI : MethodListUI
    , genericMethodsOpen : Bool
    , dnd : DragDrop.State DragElement DropElement
    , modal : Maybe ModalState
    , hasWriteRights : Bool
    , dropTarget : Maybe DropElement
    , isMethodHovered : Maybe MethodId
    , loadingTechniques : Bool
    , recClone : List Msg
    , policyMode : String
    , historyTable : Rudder.Table.Model EventLog Msg
    }


type ResourceState
    = New
    | Untouched
    | Deleted
    | Modified


type alias Resource =
    { name : String
    , state : ResourceState
    }


type alias MethodListUI =
    { filter : MethodFilter
    , docsOpen : List MethodId
    }


type alias MethodFilter =
    { name : String
    , showDeprecated : Bool
    , agent : Maybe Agent
    , state : MethodFilterState
    }


type alias TreeFilters =
    { filter : String
    , folded : List String
    }


type MethodFilterState
    = FilterOpened
    | FilterClosed


type ValidationState error
    = Unchanged
    | ValidState
    | InvalidState (List error)


type TechniqueNameError
    = PristineName
    | EmptyName
    | AlreadyTakenName


type BlockError
    = EmptyComponent
    | NoFocusError
    | ConditionError


type TechniqueIdError
    = TooLongId
    | AlreadyTakenId
    | EmptyId


type MethodCallParamError
    = ConstraintError { id : ParameterId, message : String }


type MethodCallConditionError
    = ReturnCarrigeForbidden


type alias MethodCallUiInfo =
    { mode : MethodCallMode
    , tab : MethodCallTab
    , validation : ValidationState MethodCallParamError
    , foreachUI : ForeachUI
    , editName : Bool
    }


type alias MethodBlockUiInfo =
    { mode : MethodCallMode
    , tab : MethodBlockTab
    , validation : ValidationState BlockError
    , showChildDetails : Bool
    , foreachUI : ForeachUI
    }



{- The primary state of the technique UI is YAML editing -}


type TechniqueErrorUiInfo
    = TechniqueErrorUiYamlEditing String
    | TechniqueErrorUiSaving String


type alias TechniqueUiInfo =
    { tab : Tab
    , callsUI : Dict String MethodCallUiInfo
    , blockUI : Dict String MethodBlockUiInfo
    , openedParameters : List ParameterId
    , saving : Bool
    , nameState : ValidationState TechniqueNameError
    , idState : ValidationState TechniqueIdError
    , enableDragDrop : Maybe CallId
    }


type alias TechniqueEditInfo =
    { value : String
    , editionState : TechniqueEditionState
    }


type TechniqueEditMode
    = VisualEdit
    | YamlEdit


type TechniqueEditionState
    = EnabledEdition TechniqueEditMode
    | DisabledEdition TechniqueEditMode


type UiInfo
    = CallUiInfo MethodCallUiInfo MethodCall
    | BlockUiInfo MethodBlockUiInfo MethodBlock


type MethodCallTab
    = CallParameters
    | CallConditions
    | Result
    | CallReporting
    | CallForEach


type MethodBlockTab
    = BlockConditions
    | BlockReporting
    | Children
    | BlockForEach


type MethodCallMode
    = Opened
    | Closed


type Tab
    = General
    | Parameters
    | Resources
    | Directives
    | History
    | Output
    | None


type Mode
    = Introduction
    | TechniqueErrorDetails TechniqueError TechniqueErrorUiInfo
    | TechniqueDetails Technique TechniqueState TechniqueUiInfo TechniqueEditInfo
    | CategoryDetails CategoryForm


type CheckMode
    = Import String
    | EditYaml String
    | CheckJson Technique
    | SaveYaml String



-- all events in the event loop


type Msg
    = SelectTechnique TechniqueId
    | SelectDraft DraftId
    | GetTechniques (Result (Http.Detailed.Error String) ( Http.Metadata, List (Either TechniqueError Technique) ))
    | GetDirectives (Result (Http.Detailed.Error String) ( Http.Metadata, List Directive ))
    | GetPolicyMode (Result (Http.Detailed.Error String) ( Http.Metadata, String ))
    | GetYaml (Result (Http.Detailed.Error String) ( Http.Metadata, String ))
    | SaveTechnique (Result (Http.Detailed.Error String) ( Http.Metadata, Technique ))
    | UpdateTechnique Technique
    | DeleteTechnique (Result (Http.Detailed.Error String) TechniqueId)
    | GetTechniqueResources (Result (Http.Detailed.Error String) ( Http.Metadata, List Resource ))
    | CopyResources (Result (Http.Detailed.Error Bytes) ())
    | GetCategories (Result (Http.Detailed.Error String) ( Http.Metadata, TechniqueCategory ))
    | SelectCategory TechniqueCategory
    | StartNewSubCategory TechniqueCategory
    | UpdateCategoryForm CategoryForm
    | StartSavingCategory
    | SaveCategory (Result (Http.Detailed.Error String) ( Http.Metadata, TechniqueCategory ))
    | OpenCategoryDeletionPopup DeletionCategory
    | StartDeletingCategory DeletionCategory
    | DeleteCategory (Result (Http.Detailed.Error String) String)
    | GetMethods (Result (Http.Detailed.Error String) ( Http.Metadata, Dict String Method ))
    | CheckOutJson CheckMode (Result (Http.Detailed.Error String) ( Http.Metadata, Technique ))
    | CheckOutYaml CheckMode (Result (Http.Detailed.Error String) ( Http.Metadata, String ))
    | UIMethodAction CallId MethodCallUiInfo
    | UIBlockAction CallId MethodBlockUiInfo
    | UpdateCallAndUi UiInfo
    | MethodCallModified MethodElem (Maybe UiInfo)
    | RemoveMethod CallId
    | CheckEdition String
    | UpdateEdition String
    | ToggleEdition
    | CloneElem MethodElem CallId
    | MethodCallParameterModified MethodCall ParameterId String
    | TechniqueParameterModified ParameterId TechniqueParameter
    | TechniqueParameterRemoved ParameterId
    | TechniqueParameterAdded ParameterId
    | GenerateId (String -> Msg)
    | CallApi (Model -> Cmd Msg)
    | SwitchTab Tab
    | UpdateTechniqueFilter TreeFilters
    | UpdateMethodFilter MethodFilter
    | ToggleDoc MethodId
    | ShowDoc MethodId
    | OpenMethods
    | OpenTechniques
    | NewTechnique TechniqueId
    | Ignore
    | AddMethod Method CallId
    | AddBlock CallId
    | SetCallId CallId
    | StartSaving
    | Copy String
    | GetDrafts (Dict String Draft) (List String)
    | CloneTechnique Technique (Maybe TechniqueId) TechniqueId
    | ResetTechnique
    | ResetMethodCall MethodElem
    | ToggleFilter
    | OpenDeletionPopup DeletionTechnique
    | ClosePopup Msg
    | OpenFileManager
    | Export
    | StartImport
    | ImportFile File
    | ParseImportedFile File String
    | ScrollCategory String
    | MoveStarted DragElement
    | MoveTargetChanged DropElement
    | MoveCanceled
    | MoveCompleted DragElement DropElement
      -- Sometimes drag and drop event are blocked / catched, fire it manually
    | CompleteMove
    | FinalizeImport String
    | SetMissingIds String
    | Notification (String -> Cmd Msg) String
    | DisableDragDrop
    | EnableDragDrop CallId
    | HoverMethod (Maybe CallId)
    | RudderTableMsg (Rudder.Table.Msg Msg)
    | HistoryMessage EventLogsMsg


dragDropMessages : DragDrop.Messages Msg DragElement DropElement
dragDropMessages =
    { dragStarted = MoveStarted
    , dropTargetChanged = MoveTargetChanged
    , dragEnded = MoveCanceled
    , dropped = MoveCompleted
    }


techniqueCheckState : Technique -> TechniqueCheckState
techniqueCheckState { id, name } =
    { id = id, name = name }


draftCheckState : Draft -> TechniqueCheckState
draftCheckState { id, technique } =
    { id = id, name = technique.name }


treeTechnique : Technique -> TreeTechnique
treeTechnique { id, version, name, category, elems } =
    { id = id, version = version, name = name, category = category, elems = elems }


treeTechniqueError : TechniqueError -> TreeTechnique
treeTechniqueError { id, version, category } =
    { id = id, version = version, name = id.value, category = category, elems = [] }


defaultTechniqueEditInfo : TechniqueEditInfo
defaultTechniqueEditInfo =
    TechniqueEditInfo "" (EnabledEdition VisualEdit)


techniqueEditMode : TechniqueEditionState -> TechniqueEditMode
techniqueEditMode state =
    case state of
        EnabledEdition mode ->
            mode

        DisabledEdition mode ->
            mode


toggleEditMode : TechniqueEditMode -> TechniqueEditMode
toggleEditMode mode =
    case mode of
        VisualEdit ->
            YamlEdit

        YamlEdit ->
            VisualEdit


editionStateForTab : Tab -> TechniqueEditionState -> TechniqueEditionState
editionStateForTab tab state =
    let
        mode =
            techniqueEditMode state
    in
    if hasEdition tab then
        EnabledEdition mode

    else
        DisabledEdition mode


hasEdition : Tab -> Bool
hasEdition tab =
    case tab of
        General ->
            True

        Parameters ->
            True

        Resources ->
            True

        _ ->
            False


updateMode : (Mode -> Mode) -> Model -> Model
updateMode f model =
    { model | mode = f model.mode }


updateTechniqueUi : (TechniqueUiInfo -> TechniqueUiInfo) -> Mode -> Mode
updateTechniqueUi f mode =
    case mode of
        TechniqueDetails technique state ui editInfo ->
            TechniqueDetails technique state (f ui) editInfo

        _ ->
            mode


updateTechniqueEditInfo : (TechniqueEditInfo -> TechniqueEditInfo) -> Mode -> Mode
updateTechniqueEditInfo f mode =
    case mode of
        TechniqueDetails technique state ui editInfo ->
            TechniqueDetails technique state ui (f editInfo)

        _ ->
            mode


updateEditionState : (TechniqueEditionState -> TechniqueEditionState) -> TechniqueEditInfo -> TechniqueEditInfo
updateEditionState f editInfo =
    { editInfo | editionState = f editInfo.editionState }


setEditValue : String -> TechniqueEditInfo -> TechniqueEditInfo
setEditValue value editInfo =
    { editInfo | value = value }


setTab : Tab -> TechniqueUiInfo -> TechniqueUiInfo
setTab tab ui =
    { ui | tab = tab }
