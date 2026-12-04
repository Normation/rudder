module Groups.DataTypes exposing (..)

import Compliance.DataTypes exposing (ComplianceDetails)
import Dict exposing (Dict)
import GroupRelatedRules.DataTypes exposing (GroupId)
import Http exposing (Error)
import NaturalOrdering as N
import Rudder.Filters exposing (SearchFilterState)
import Rudder.Table exposing (Model)
import Time
import Ui.Datatable exposing (Category, SubCategories(..), TableFilters)


type alias Model =
    { contextPath : String
    , mode : Mode
    , ui : UI
    , groupsTree : Category Group
    , groupsCompliance : GroupsCompliance
    , groupsTable : Rudder.Table.Model GroupWithCompliance Msg
    , csvExportOptions : Rudder.Table.CsvExportOptions GroupWithCompliance Msg
    }


type Mode
    = Loading
    | GroupTable
    | ExternalTemplate


{-| Not having rights for groups compliance is a valid state, see <https://issues.rudder.io/issues/29893>
and GroupTableCompliance.
-}
type GroupsCompliance
    = GroupsCompliance (Dict String GroupComplianceSummary)
    | NoGroupsComplianceRights
    | NoGroupsCompliance


type alias GroupComplianceSummary =
    { id : GroupId
    , targeted : ComplianceSummaryValue
    , global : ComplianceSummaryValue
    }


type alias ComplianceSummaryValue =
    { compliance : Float
    , complianceDetails : ComplianceDetails
    }


type alias Group =
    { id : GroupId
    , name : String
    , description : String
    , category : Maybe String
    , dynamic : Bool
    , enabled : Bool
    , target : String
    }


{-| There can be partial loading due to compliance data having restriction on user rights.
Therefore, in addition to "absent", we need a specific "no rights" representation.
-}
type GroupTableCompliance
    = GroupTableCompliance ComplianceSummaryValue
    | NoGroupTableComplianceRights
    | NoGroupTableCompliance


type alias GroupWithCompliance =
    { id : GroupId
    , name : String
    , category : Maybe String
    , globalCompliance : GroupTableCompliance
    , targetedCompliance : GroupTableCompliance
    }


getSubElems : Category a -> List (Category a)
getSubElems cat =
    case cat.subElems of
        SubCategories subs ->
            subs


type alias UI =
    { groupFilters : Filters
    , modal : ModalState
    , hasWriteRights : Bool
    , loadingGroups : Bool
    }


type ModalState
    = NoModal
    | ExternalModal


type alias Filters =
    { filter : SearchFilterState
    , folded : List String
    }



-- The fixed group category ID for the root group category


rootGroupCategoryId : String
rootGroupCategoryId =
    "GroupRoot"


type Msg
    = OpenModal
    | CloseModal
    | DisplayExternalTemplate
    | LoadGroupTable
    | OpenGroupDetails GroupId
    | OpenCategoryDetails String
    | FoldAllCategories Filters
    | GetGroupsTreeResult (Result Error (Category Group)) Bool
    | GetGroupsComplianceResult (Result Error (List GroupComplianceSummary))
    | UpdateGroupFoldedFilters String
    | UpdateGroupSearchFilters SearchFilterState
    | RudderTableMsg (Rudder.Table.Msg Msg)
    | ExportCsvWithCurrentDate Time.Posix



-- Get all group ids in the tree, sorted the way they are top-down in the tree view : by name


treeIds : Category Group -> List GroupId
treeIds category =
    let
        sortByName =
            List.sortWith (\c1 c2 -> N.compare c1.name c2.name)

        subElems =
            case category.subElems of
                SubCategories l ->
                    sortByName l
    in
    category.elems
        |> sortByName
        |> List.map .id
        |> List.append (subElems |> List.concatMap treeIds)



-- Get all group ids of the tree, to fetch their compliance summary


allGroupIds : Model -> List GroupId
allGroupIds model =
    treeIds model.groupsTree
