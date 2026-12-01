// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BuildInfo(HashMap<String, String>);

impl BuildInfo {
    pub fn get(&self, key: &str) -> Option<String> {
        self.0.get(key).map(String::to_string)
    }

    pub fn version(&self) -> Option<String> {
        self.get("rudder_version")
    }

    pub fn msi_version(&self) -> Option<String> {
        self.get("rudder_msi_version")
    }
}

impl FromStr for BuildInfo {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let h: HashMap<String, String> = s
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        Ok(Self(h))
    }
}

impl fmt::Display for BuildInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut entries: Vec<_> = self.0.iter().collect();
        entries.sort();
        for (k, v) in entries {
            writeln!(f, "{k}={v}")?;
        }
        Ok(())
    }
}
