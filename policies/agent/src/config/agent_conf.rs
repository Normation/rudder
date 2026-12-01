// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use std::{collections::BTreeMap, path::PathBuf};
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

#[derive(Deserialize, Serialize, Debug)]
pub struct AgentConf {
    #[serde(default)]
    pub cert_validation: bool,
    #[serde(default = "default_https_port")]
    pub https_port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub https_proxy: Option<String>,
    #[serde(default)]
    pub https_only: bool,
    #[serde(flatten)]
    pub other: BTreeMap<String, RawValue>,
}

fn default_https_port() -> u16 {
    443
}

impl Default for AgentConf {
    fn default() -> Self {
        AgentConf {
            cert_validation: false,
            https_port: default_https_port(),
            https_proxy: None,
            https_only: true,
            other: BTreeMap::new(),
        }
    }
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
        match toml::from_str(&content) {
            Ok(ac) => Ok(ac),
            Err(_) => {
                debug!(
                    "The agent configuration file '{}' is not a valid TOML file. Trying key=value parsing.",
                    path.display()
                );
                Self::load_as_legacy(&content)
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
        match toml::from_str(&s) {
            Ok(ac) => Ok(ac),
            Err(_) => {
                debug!(
                    "The agent configuration content is not a valid TOML. Trying key=value parsing."
                );
                Self::load_as_legacy(&s)
            }
        }
    }
}

impl fmt::Display for AgentConf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let toml = toml::to_string(&self).map_err(|_| fmt::Error)?;
        f.write_str(&toml)
    }
}
