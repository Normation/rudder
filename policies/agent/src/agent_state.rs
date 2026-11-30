// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::config::{AgentConf, AgentStatus, BuildInfo, PolicyParams};
use crate::paths::Paths;
use serde::{Deserialize, Serialize};
use std::ffi::os_str::Display;
use std::marker::PhantomData;
use std::path::PathBuf;
use tracing::debug;
use anyhow::{Result, bail, Context};
use std::fmt;
use std::str::FromStr;
use std::net::{Ipv4Addr, Ipv6Addr};

/// Generic type ro read/write from a JSON file
pub struct JsonFile<T> {
    path: PathBuf,
    _t: PhantomData<T>
}

impl<T> JsonFile<T>
    where
    T: FromStr + fmt::Display,
    T::Err: Into<anyhow::Error>,
{
    pub fn new(path: &PathBuf) -> Self {
        Self {
            path: path.clone(),
            _t: PhantomData
        }
    }

    pub fn load(&self) -> Result<Option<T>> {
        if !self.path.exists() {
            Ok(None)
        } else {
            let raw = std::fs::read_to_string(&self.path)
                .with_context(||format!("Could not read JsonFile '{}'", self.path.display()))?;
            let content = raw.trim();
            Ok(Some(T::from_str(content).map_err(Into::into)?))
        }
    }
}

/// Generic type to read/write from a simple Text file
/// Sub type must implement TryFrom<&str> and Display
pub struct TextFile<T> {
    path: PathBuf,
    _t: PhantomData<T>
}
impl<T> TextFile<T>
    where
    T: FromStr + fmt::Display,
    T::Err: Into<anyhow::Error>,
{

    pub fn new(path: &PathBuf) -> Self {
        Self {
            path: path.clone(),
            _t: PhantomData
        }
    }

    /// Returns Ok(None) if the target file does not exist yet
    pub fn load(&self) -> Result<Option<T>> {
        if !self.path.exists() {
            Ok(None)
        } else {
            let raw = std::fs::read_to_string(&self.path)
                .with_context(||format!("Could not read TextFile '{}'", self.path.display()))?;
            let content = raw.trim();
            Ok(Some(T::from_str(content).map_err(Into::into)?))
        }
    }

    pub fn save(&self, value: &str) -> Result<()> {
        std::fs::write(&self.path, value.to_string()).with_context(|| format!("Could not write data '{}' to the TextFile '{}'", value, self.path.display()))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NodeId(String);

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for NodeId {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let is_uuid = s.len() == 36
            && s.chars().enumerate().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => c == '-',
                _ => c.is_ascii_hexdigit(),
            });
        if s == "root" || is_uuid {
            Ok(Self(s.to_owned()))
        } else {
            bail!("The node id format is incorrect. It should either be 'root' or a valid UUID. Found '{s}'")
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum Host {
    Name(String),
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr)
}

// taken from https://github.com/pop-os/hostname-validator/tree/master
// // Copyright 2018-2022 System76 <info@system76.com>
// SPDX-License-Identifier: MIT
pub fn is_valid_hostname(hostname: &str) -> bool {
    fn is_valid_char(byte: u8) -> bool {
        (b'a'..=b'z').contains(&byte)
            || (b'A'..=b'Z').contains(&byte)
            || (b'0'..=b'9').contains(&byte)
            || byte == b'-'
            || byte == b'.'
    }

    !(hostname.bytes().any(|byte| !is_valid_char(byte))
        || hostname.split('.').any(|label| {
            label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
        })
        || hostname.is_empty()
        || hostname.len() > 253)
}

impl FromStr for Host {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> std::prelude::v1::Result<Self, Self::Err> {
        if let Ok(ipv6) = s.parse::<Ipv6Addr>() {
            return Ok(Host::Ipv6(ipv6))
        }
        if let Ok(ipv4) = s.parse::<Ipv4Addr>() {
            return Ok(Host::Ipv4(ipv4))
        }
        // Validate that it is a correct hostname and not a broken address
        if is_valid_hostname(s) {
            return Ok(Host::Name(s.to_string()))
        }
        bail!("the policy server hostname does not follow the RFC 1123")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PolicyServer {
    host: Host,
    #[serde(skip_serializing)]
    _port: Option<u16>
}

impl fmt::Display for PolicyServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl FromStr for PolicyServer {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // No optional deprecated port for ipv6 parsing
        if let Ok(ipv6) = s.parse::<Ipv6Addr>() {
            return Ok(Self { host: Host::Ipv6(ipv6), _port: None })
        }
        // If not an ipv6, split on `:` in case of optional port definition
        match s.split_once(':') {
            None => Ok(Self { host: s.parse()?, _port: None }),
            Some((host, port)) => {
                Ok(Self { host: host.parse()?, _port: Some(port.parse()?) })
            }
        }
    }
}


/// Common reader to load values from the filesystem.
/// This only reads/sets values. It does not hold any data.
#[derive(Debug)]
pub struct AgentState {
    pub paths: Paths,
}

impl AgentState {
    pub fn new(paths: Paths) -> Self { Self { paths }}
    pub fn unix() -> Self { Self::new(Paths::unix()) }
    pub fn windows() -> Self { Self::new(Paths::windows()) }

    pub fn snapshot(&self) -> Result<AgentStateSnapshot> {
        Ok(AgentStateSnapshot {
            uuid: self.node_id().load()?,
            policy_server: self.policy_server().load()?,
            policy_params: self.policy_params().load()?,
            agent_conf: (),
            build_info: (),
            status: ()
        })
    }

    pub fn node_id(&self) -> TextFile<NodeId> {
        TextFile::new(&self.paths.node_id)
    }

    pub fn policy_server(&self) -> TextFile<PolicyServer> {
        TextFile::new(&self.paths.policy_server)
    }

    pub fn policy_params(&self) -> JsonFile<PolicyParams> {
        JsonFile::new(&self.paths.rudder_json)
    }

    //pub fn test(
    //    root: PathBuf,
    //    policy_params: PolicyParams,
    //    agent_conf: AgentConf,
    //    build_info: BuildInfo,
    //) -> Result<AgentState, anyhow::Error> {
    //    let uuid = read_trimmed_string(constants::UUID_PATH);
    //    let policy_server = read_trimmed_string(constants::POLICY_SERVER_CONF_PATH);
    //    let status =
    //        AgentStatus::load_from_file(&PathBuf::from(&root).join(constants::DISABLE_AGENT_PATH));
    //    let state = AgentState {
    //        root,
    //        policy_params,
    //        agent_conf,
    //        build_info,
    //        uuid,
    //        policy_server,
    //        status,
    //    };
    //    Ok(state)
    //}
}

/// A serializable snapshot of the agent state
#[derive(Serialize, Deserialize, Debug)]
pub struct AgentStateSnapshot {
    //#[serde(rename = "rudderFolder")]
    //pub root: PathBuf,
    #[serde(rename = "systemParams")]
    pub policy_params: Option<PolicyParams>,
    #[serde(rename = "agentConf")]
    pub agent_conf: AgentConf,
    #[serde(rename = "nodeId")]
    pub uuid: Option<NodeId>,
    pub policy_server: Option<PolicyServer>,
    pub build_info: BuildInfo,
    pub status: AgentStatus,
}

fn read_trimmed_string(path: &str) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(content) => Some(content.trim().to_string()),
        Err(e) => {
            debug!("{}", e);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use tempfile::TempDir;

    #[test]
    fn missing_file_is_none() {
        let file = TextFile::<NodeId>::new(&PathBuf::from("/path/that/does/not/exist"));
        assert!(file.load().unwrap().is_none())
    }
}
