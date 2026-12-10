module Onboarding.DataTypes exposing (..)


type alias Model =
    { contextPath : String
    , currentTab : Tab
    }


type Tab
    = Welcome
    | ConfigureLicense
    | Offline
    | Success


type Msg
    = CheckAccessToRepository
