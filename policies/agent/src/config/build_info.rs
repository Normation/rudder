// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use tracing::debug;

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

    fn parse_legacy(s: &str) -> anyhow::Result<Self> {
        let h: HashMap<String, String> = s
            .lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        Ok(Self(h))
    }
}

impl FromStr for BuildInfo {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match serde_json::from_str(s) {
            Ok(v) => Ok(v),
            Err(_) => {
                debug!(
                    "The agent version file is not a valid JSON file. Trying key=value parsing."
                );
                Self::parse_legacy(s)
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_format() {
        let b = BuildInfo::from_str(
            r#"
        {
"git_ref": "branches/rudder/10.0",
"main_version": "10.0.0",
"nightly_tag": "git202611240130",
"release_step": "alpha1",
"repository_version": "10.0-nightly",
"rudder-agent_commit": "beba2142d27de9e1f0993035b5d13ff98a2af864",
"rudder-api-client_commit": "1f9e840d71bf0a1e8993ea33aa9e5561b4b35462",
"rudder-doc_commit": "e60a4e6689f285b93b9c5b6569bd9f1664c54472",
"rudder-packages_commit": "398a493cb61d1134d59bd5193a76abce4fb608bf",
"rudder-techniques_commit": "8a03e766cfae6d1a2eb7e02ea922355ef392b55f",
"rudder_commit": "822cd3b317ef6f8e6e7cf813e6ea1dfc37d535a1",
"rudder_msi_version": "10.0.0.0003627973",
"rudder_version": "10.0.0~alpha1~git202611240130",
"version": "10.0.0~alpha1~git202611240130"
}
"#,
        )
        .unwrap();
        assert_eq!(b.msi_version(), Some("10.0.0.0003627973".to_string()));
        assert_eq!(
            b.version(),
            Some("10.0.0~alpha1~git202611240130".to_string())
        );
    }

    #[test]
    fn parses_linux_legacy_format() {
        let b = BuildInfo::from_str(
            r#"
rudder_version=9.2.1
main_version=9.2.1
release_step=9.2.1
nightly_tag=
repository_version=9.2.1
git_ref=9.2.1
rudder_commit=22be625528e58183eedcab4ec5562cbb0d8ccc74
rudder-techniques_commit=5b9cce1c54a67503778dd0bbae7f925cd6dc6002
rudder-doc_commit=30c9783a1bda2b3b569227937b30761b1f1d250e
rudder-packages_commit=c341301174e4b44f1d5ef9ef0363be4f8de38ee6
rudder-agent_commit=c6ea96fe266eb4f22a92ba604936103306966db9
rudder-api-client_commit=1dd231387eca1870bd0f08830563742c56abe2d5
rudder-packages_git_ref=9.2.1
rudder-packages_commit=c341301174e4b44f1d5ef9ef0363be4f8de38ee6
build-date=Wed Nov  4 09:53:52 CET 2026
"#,
        )
        .unwrap();
        assert_eq!(b.msi_version(), None);
        assert_eq!(b.version(), Some("9.2.1".to_string()));
    }
}
