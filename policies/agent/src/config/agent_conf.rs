// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use toml::{Table, Value};
use tracing::debug;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RawValue {
    Bool(bool),
    Int(i64),
    Str(String),
}

impl fmt::Display for RawValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RawValue::Bool(b) => write!(f, "{b}"),
            RawValue::Int(i) => write!(f, "{i}"),
            RawValue::Str(s) => f.write_str(s),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Serialize)]
#[serde(from = "String", into = "String")]
pub enum Proxy {
    /// Use the proxy configured on the system
    System,
    Url(String),
}

impl FromStr for Proxy {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::from(s.to_owned()))
    }
}

impl From<String> for Proxy {
    fn from(s: String) -> Self {
        match s.as_str() {
            "system" => Proxy::System,
            _ => Proxy::Url(s),
        }
    }
}

impl From<Proxy> for String {
    fn from(proxy: Proxy) -> Self {
        match proxy {
            Proxy::System => "system".to_string(),
            Proxy::Url(url) => url,
        }
    }
}

#[derive(Default, Deserialize, Serialize, Debug, PartialEq)]
pub struct AgentConf {
    #[serde(default)]
    pub cert_validation: bool,
    #[serde(default)]
    pub https_port: Option<u16>,
    #[serde(default)]
    pub https_proxy: Option<Proxy>,
    #[serde(default)]
    pub https_only: bool,
    #[serde(default)]
    pub server: Option<String>,
    #[serde(default)]
    pub inventory: Option<String>,
    #[serde(flatten)]
    pub other: BTreeMap<String, RawValue>,
}

impl AgentConf {
    /// Parse the configuration file as Key = Value lines.
    /// Ignore comments
    /// Fails if the file contains a TOML like section
    fn load_as_legacy(s: &str) -> Result<Self> {
        let mut table = Table::new();
        for (n, line) in s.lines().enumerate() {
            let n = n + 1;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                bail!(
                    "agent.conf line {n}: {line}\nUnparsable TOML like section. The agent configuration file must either use plain key value legacy format, or valid TOML format"
                );
            }
            let Some((key, value)) = line.split_once('=') else {
                bail!(
                    "agent.conf line {n}: {line}\nUnparsable line. The file must either be a valid TOML, or only contains empty, comments, or key=value lines"
                );
            };
            let key = key.trim();
            if key.is_empty() {
                bail!("agent.conf line {n}: {line}\nKey can not be empty in a key=value line");
            }
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            let value = if let Some(quoted) =
                value.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
            {
                Value::String(quoted.to_string())
            } else if let Some(quoted) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\''))
            {
                Value::String(quoted.to_string())
            } else if let Ok(b) = value.parse::<bool>() {
                Value::Boolean(b)
            } else if let Ok(i) = value.parse::<i64>() {
                Value::Integer(i)
            } else {
                Value::String(value.to_string())
            };
            table.insert(key.to_string(), value);
        }
        Ok(Value::Table(table).try_into()?)
    }

    pub fn load_from_file(path: &PathBuf) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        Self::load(&content)
    }

    pub fn load(content: &str) -> Result<Self> {
        match toml::from_str(content) {
            Ok(ac) => Ok(ac),
            Err(_) => {
                debug!(
                    "The agent configuration file is not a valid TOML file. Trying key=value parsing."
                );
                Self::load_as_legacy(content)
            }
        }
    }

    pub fn save_to_file(&self, path: &PathBuf) -> Result<(), anyhow::Error> {
        let content = toml::to_string(&self)?;
        std::fs::write(path, content)?;
        Ok(())
    }
}

impl FromStr for AgentConf {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::load(s)
    }
}

impl fmt::Display for AgentConf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let toml = toml::to_string(&self).map_err(|_| fmt::Error)?;
        f.write_str(&toml)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[test]
    fn parses_toml_format() {
        let a: AgentConf = AgentConf::load(
            r#"
        # some comments
        https_proxy = "https://proxy.example.com:3128"
        cert_validation = true
        https_only = true
        test =    true
"#,
        )
        .unwrap();
        assert!(a.cert_validation);
        assert_eq!(a.https_port, None);
        assert_eq!(
            a.https_proxy.unwrap(),
            Proxy::Url("https://proxy.example.com:3128".to_string())
        );
        assert!(a.https_only);
        assert_eq!(a.other.get("test").unwrap(), &RawValue::Bool(true));
    }

    #[test]
    fn parses_empty_legacy_format() {
        let a: AgentConf = AgentConf::load(
            r#"
# some comments
"#,
        )
        .unwrap();
        assert!(!a.cert_validation);
        assert_eq!(a.https_port, None);
        assert_eq!(a.https_proxy, None);
        assert!(!a.https_only);
    }

    #[test]
    fn parses_legacy_format() {
        let a: AgentConf = AgentConf::load(
            r#"
# some comments
https_proxy = https://proxy.example.com:3128
cert_validation = true
https_only = true
test =    true
"#,
        )
        .unwrap();
        assert!(a.cert_validation);
        assert_eq!(a.https_port, None);
        assert_eq!(
            a.https_proxy.unwrap(),
            Proxy::Url("https://proxy.example.com:3128".to_string())
        );
        assert!(a.https_only);
        assert_eq!(a.other.get("test").unwrap(), &RawValue::Bool(true));
    }

    #[test]
    fn parses_real_life_example() {
        let a: AgentConf = AgentConf::load(
            r#"
## This file contains the local agent settings, mainly related to agent-server communication.

# Overrides/replaces the policy server host configured in policy_server.dat
# There is usually no need to set it.
#
server=

# Port to use for HTTPS communication with the server
#
https_port=443

# Proxy for HTTPS communication with the server
#
https_proxy=

# Enforce using only the HTTPS protocol, disable the communications over port 5309
# and the `rudder-cf-serverd` service.
#
https_only=false

# Use standard PKI-based certificate validation instead of the built-in pinning mechanism.
# WARNING: It requires specific configuration before being enabled, see:
# https://docs.rudder.io/reference/current/administration/security.html#_using_https_port_443_only_between_rudder_server_and_nodes
#
cert_validation=false

# Backend to use for the inventory, can be:
# - "fusion": the default backend, providing the full inventory
# - "module": a lighter experimental backend, providing a small subset of the inventory
#
inventory=fusion

"#,
        )
        .unwrap();
        assert!(!a.cert_validation);
        assert!(!a.https_only);
        assert_eq!(a.https_port, Some(443));
        assert_eq!(a.https_proxy, None);
        assert_eq!(a.inventory, Some("fusion".to_string()));
        assert_eq!(a.server, None);
    }

    #[test]
    fn missing_and_empty_files_are_equivalent() {
        assert_eq!(AgentConf::default(), AgentConf::load("").unwrap());
    }

    #[rstest]
    #[case::toml("https_proxy = \"system\"")]
    #[case::legacy("https_proxy=system")]
    fn parses_system_proxy(#[case] content: &str) {
        let a = AgentConf::load(content).unwrap();
        assert_eq!(a.https_proxy, Some(Proxy::System));
        // Value expected by the Windows agent
        assert_eq!(serde_json::to_value(&a).unwrap()["https_proxy"], "system");
    }
}
