// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::config::{AgentConf, BuildInfo, NodeId, PolicyParams, PolicyServer};
use crate::paths::Paths;
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::fmt;
use std::fs;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tracing::debug;

mod network;
mod security;

pub use network::NetworkSettings;
pub use security::{
    ClientAuthentication, ClientCert, SecuritySettings, ServerAuthentication, Transport, TrustStore,
};

/// Generic type to read/write flag files
#[derive(Debug, Clone)]
pub struct FlagFile(PathBuf);
impl FlagFile {
    pub fn is_set(&self) -> bool {
        self.0.exists()
    }

    pub fn since(&self) -> Option<DateTime<Utc>> {
        fs::metadata(&self.0)
            .ok()
            .and_then(|m| m.modified().ok())
            .map(DateTime::<Utc>::from)
    }

    pub fn set(&self) -> Result<()> {
        fs::File::create(&self.0)
            .with_context(|| format!("Could not set flag file '{}'", self.0.display()))?;
        Ok(())
    }

    pub fn unset(&self) -> Result<()> {
        fs::remove_file(&self.0)
            .with_context(|| format!("Could not unset flag file '{}'", self.0.display()))?;
        Ok(())
    }
}

impl Serialize for FlagFile {
    fn serialize<S>(&self, serializer: S) -> std::prelude::v1::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_bool(self.is_set())
    }
}

/// Generic type to read/write from a simple Text file
/// Sub type must implement TryFrom<&str> and Display
pub struct TextFile<T> {
    path: PathBuf,
    _t: PhantomData<T>,
}
impl<T> TextFile<T>
where
    T: FromStr + fmt::Display,
    T::Err: Into<anyhow::Error>,
{
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf().clone(),
            _t: PhantomData,
        }
    }

    /// Returns Ok(None) if the target file does not exist yet
    pub fn load(&self) -> Result<Option<T>> {
        if !self.path.exists() {
            debug!("Config file '{}' does not exist", self.path.display());
            Ok(None)
        } else {
            debug!("Loading config file '{}'", self.path.display());
            let raw = std::fs::read_to_string(&self.path)
                .with_context(|| format!("Could not read TextFile '{}'", self.path.display()))?;
            let content = raw.trim();
            Ok(Some(T::from_str(content).map_err(Into::into)?))
        }
    }

    pub fn save(&self, value: &str) -> Result<()> {
        debug!("Writing config file '{}'", self.path.display());
        std::fs::write(&self.path, value).with_context(|| {
            format!(
                "Could not write data '{}' to the TextFile '{}'",
                value,
                self.path.display()
            )
        })?;
        Ok(())
    }
}

/// Common reader to load values from the filesystem.
/// This only reads/sets values. It does not hold any data.
#[derive(Debug, Serialize)]
pub struct AgentState {
    pub paths: Paths,
}

impl AgentState {
    pub fn new(paths: Paths) -> Self {
        Self { paths }
    }
    pub fn unix() -> Self {
        Self::new(Paths::unix())
    }
    pub fn windows() -> Self {
        Self::new(Paths::windows())
    }

    pub fn snapshot(&self) -> Result<AgentStateSnapshot> {
        Ok(AgentStateSnapshot {
            root: self.paths.root.clone(),
            uuid: self.node_id().load()?,
            policy_server: self.policy_server().load()?,
            policy_params: self.policy_params().load()?,
            // The agent conf can never be None, it must at least default
            agent_conf: self.agent_conf().load()?.unwrap_or_default(),
            build_info: self.build_info().load()?,
            disable: self.disable().is_set(),
        })
    }

    pub fn node_id(&self) -> TextFile<NodeId> {
        TextFile::new(&self.paths.node_id)
    }

    pub fn policy_server(&self) -> TextFile<PolicyServer> {
        TextFile::new(&self.paths.policy_server)
    }

    pub fn policy_params(&self) -> TextFile<PolicyParams> {
        TextFile::new(&self.paths.rudder_json)
    }

    pub fn agent_conf(&self) -> TextFile<AgentConf> {
        TextFile::new(&self.paths.agent_conf)
    }

    pub fn build_info(&self) -> TextFile<BuildInfo> {
        TextFile::new(&self.paths.build_info)
    }

    /// Resolve both settings from the same contents of agent.conf and rudder.json.
    pub fn client_settings(&self) -> Result<(NetworkSettings, SecuritySettings)> {
        let policy_server = self.policy_server().load()?.context(
            "No policy server configured, please run 'rudder agent policy-server' and retry",
        )?;
        let conf = self.agent_conf().load()?.unwrap_or_default();
        let params = self.policy_params().load()?;
        let network = NetworkSettings::resolve(policy_server, &conf, params.as_ref())?;
        let security = SecuritySettings::resolve(&self.paths, &conf, params.as_ref())?;
        Ok((network, security))
    }

    /// Same as in [`Self::client_settings`], but works without a policy server.
    pub fn security_settings(&self) -> Result<SecuritySettings> {
        let conf = self.agent_conf().load()?.unwrap_or_default();
        let params = self.policy_params().load()?;
        SecuritySettings::resolve(&self.paths, &conf, params.as_ref())
    }

    /// The certificate to use when it is explicitly requested, whatever the security settings
    pub fn client_cert(&self) -> ClientCert {
        ClientCert::find(&self.paths)
    }

    pub fn disable(&self) -> FlagFile {
        FlagFile(self.paths.disable_agent.clone())
    }

    // Option<FlagFile> as the feature is not supported on Windows yet
    pub fn force_audit(&self) -> Option<FlagFile> {
        self.paths.force_audit.clone().map(FlagFile)
    }
}

/// A serializable snapshot of the agent state
#[derive(Serialize)]
pub struct AgentStateSnapshot {
    #[serde(rename = "rudderFolder")]
    pub root: PathBuf,
    #[serde(rename = "systemParams")]
    pub policy_params: Option<PolicyParams>,
    #[serde(rename = "agentConf")]
    pub agent_conf: AgentConf,
    #[serde(rename = "nodeId")]
    pub uuid: Option<NodeId>,
    pub policy_server: Option<PolicyServer>,
    pub build_info: Option<BuildInfo>,
    pub disable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_none() {
        let file = TextFile::<NodeId>::new(&PathBuf::from("/path/that/does/not/exist"));
        assert!(file.load().unwrap().is_none())
    }

    #[test]
    fn resolves_client_settings_from_local_and_policy_files() {
        let dir = tempfile::tempdir().unwrap();
        let state = AgentState::new(Paths {
            policy_server: dir.path().join("policy_server.dat"),
            agent_conf: dir.path().join("agent.conf"),
            rudder_json: dir.path().join("rudder.json"),
            ..Paths::unix()
        });
        fs::write(&state.paths.policy_server, "policy.example.com").unwrap();
        fs::write(&state.paths.agent_conf, "server=local\nhttps_only=true").unwrap();
        fs::write(
            &state.paths.rudder_json,
            r#"{"HTTPS_POLICY_DISTRIBUTION_PORT":"4443","POLICY_SERVER_KEY_HASH":"test-pin"}"#,
        )
        .unwrap();

        let (network, security) = state.client_settings().unwrap();
        assert_eq!(network.url("/test"), "https://local:4443/test");
        assert_eq!(security.transport, Transport::HttpsOnly);
        assert_eq!(
            security.server_authentication,
            ServerAuthentication::Pinned("test-pin".to_owned())
        );
    }
}
