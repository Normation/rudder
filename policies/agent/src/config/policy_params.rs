// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;
use std::str::FromStr;
/// This file is read only and either distributed by the policy server or by the initial policies
/// The CLI should never modify it. As the format could change and the types are mostly legacy (with
/// string such as "true" in the JSON), do not type or validate anything.
/// Add typed field accessors for specific fields so the CLI can access them from an unified API
#[derive(Deserialize, Serialize, Debug)]
pub struct PolicyParams(Map<String, Value>);

impl PolicyParams {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    pub fn node_kind(&self) -> Option<String> {
        self.get("RUDDER_NODE_KIND")
            .as_ref()
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    pub fn report_mode(&self) -> Option<String> {
        self.get("RUDDER_REPORT_MODE")
            .as_ref()
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    pub fn config_id(&self) -> Option<String> {
        self.get("RUDDER_NODE_CONFIG_ID")
            .as_ref()
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    pub fn run_interval(&self) -> Option<i64> {
        match self.get("AGENT_RUN_INTERVAL") {
            None => None,
            Some(s) => s.as_i64(),
        }
    }
    pub fn policy_server_key_hash(&self) -> Option<String> {
        self.get("POLICY_SERVER_KEY_HASH")
            .as_ref()
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    pub fn cert_validation(&self) -> Option<bool> {
        match self.get("POLICY_SERVER_CERT_VALIDATION") {
            None => None,
            Some(s) => s.as_bool(),
        }
    }

    pub fn policy_server_secure_validation(&self) -> Option<bool> {
        match self.get("POLICY_SERVER_SECURE_VALIDATION") {
            None => None,
            Some(s) => s.as_bool(),
        }
    }

    pub fn policy_server_cert_ca(&self) -> Option<String> {
        self.get("POLICY_SERVER_SECURE_VALIDATION")
            .as_ref()
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    pub fn davuser(&self) -> Option<String> {
        self.get("DAVUSER")
            .as_ref()
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }

    pub fn davpassword(&self) -> Option<String> {
        self.get("DAVPASSWORD")
            .as_ref()
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    }
}

impl FromStr for PolicyParams {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        serde_json::from_str::<PolicyParams>(s).map_err(Into::into)
    }
}

impl fmt::Display for PolicyParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let json = &serde_json::to_string(self).map_err(|_| fmt::Error)?;
        f.write_str(json)
    }
}
