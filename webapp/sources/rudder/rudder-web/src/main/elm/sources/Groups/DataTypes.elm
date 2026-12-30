module Groups.DataTypes exposing (..)

import Compliance.DataTypes exposing (ComplianceDetails)
import Date
import Dict exposing (Dict)
import GroupRelatedRules.DataTypes exposing (GroupId)
import Http exposing (Error)
import NaturalOrdering as N
import Rudder.Filters exposing (SearchFilterState)
import Rudder.Table exposing (Model)
import Tenants.SecurityTag exposing (SecurityTag)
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
    , security : Maybe SecurityTag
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
    | ExportCsvWithCurrentDate Rudder.Table.CsvExportType Date.Date


{-| The payload to fetch compliance summary: "all" groups + special ones
-}
type TargetFilterAll
    = TargetFilterAll (List GroupId)


{-| The fixed group category ID for the root group category
-}
rootGroupCategoryId : String
rootGroupCategoryId =
    "GroupRoot"


{-| Specialisation of some targets within the group tree: the system ones get merged, so targets are mixed with groups.
However we want to treat the system targets specifically to get their compliance along with all groups,
see <https://issues.rudder.io/issues/29893>.
It is equivalent to parsing RuleTarget's Special sub-case in Rules app: ignore "group:\*" targets
-}
specialGroupTargetIds : Category Group -> List GroupId
specialGroupTargetIds category =
    let
        subElems =
            case category.subElems of
                SubCategories l ->
                    l

        toGroupId s =
            if String.startsWith "group:" s then
                Nothing

            else
                Just (GroupId s)
    in
    category.elems
        |> List.filterMap (.target >> toGroupId)
        |> List.append (subElems |> List.concatMap specialGroupTargetIds)


targetFilterString : TargetFilterAll -> String
targetFilterString (TargetFilterAll special) =
    "all"
        :: List.map .value special
        |> String.join ","
