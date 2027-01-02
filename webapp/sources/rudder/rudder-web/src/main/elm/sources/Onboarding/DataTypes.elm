module Onboarding.DataTypes exposing (..)

import Http exposing (Error)
import List exposing (..)


type Section
    = Welcome
    | Account SectionState AccountSettings {- | Metrics SectionState MetricsState -}
    | GettingStarted SectionState


type SectionState
    = Default
    | Visited
    | Completed
    | Warning


type MetricsState
    = NotDefined


type LicenseStatus
    = GlobalLicense
    | NoGlobalLicense



{- | NoMetrics
   | Minimal
   | Complete
-}


type alias AccountSettings =
    { username : Maybe String --- username == License ID
    , password : Maybe String
    }


type alias Model =
    { contextPath : String
    , sections : List Section
    , activeSection : Int
    , animation : Bool
    , saveAccountFlag : Bool
    , saveMetricsFlag : Bool
    }


type Msg
    = ChangeActiveSection Int
    | GoToLast
    | UpdateSection Int Section
    | GetAccountSettings (Result Error AccountSettings) {- | GetMetricsSettings  (Result Error MetricsState   ) -}
    | SubmitLicenseCredentials
    | PostAccountSettings (Result Error AccountSettings) {- | PostMetricsSettings (Result Error MetricsState   ) -}
    | GetLicenseStatus (Result Error LicenseStatus)
    | FinishSetup
    | SetupDone (Result Error Bool)
    | Redirect
