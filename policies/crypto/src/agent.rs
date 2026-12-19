// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The agent's cryptographic configuration: its identity (key pair and certificate),
//! the certificate it presents over HTTPS, and how it authenticates its server.
//!
//! Two entry points: [`read`] reports the configuration as it is, [`check`] first
//! repairs what it can, as `agent check` does (`check_and_fix_keys` in
//! `rudder-agent/share/commands/agent-check`). Both take the backend as a type
//! parameter: `agent::check::<DefaultBackend>(&AgentFiles::standard())`.

mod check;
mod config;
mod settings;

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::Result;

pub use check::{
    CheckActions, CheckReport, DerivedFileOutcome, PrivateKeyOutcome, ReplaceReason, check,
};
pub use config::{
    AgentConfig, AgentFile, AgentPrivateKey, Found, HttpsClient, Identity, PinSource, Problem,
    ServerAuthentication, Transport, TrustAnchors,
};

use crate::{
    backend::Backend, certificate::agent_certificate_default_path,
    key::agent_private_key_default_path,
};

/// Every file the agent's cryptographic configuration is read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentFiles {
    /// `uuid.hive`
    pub node_id: PathBuf,
    /// The local settings, `agent.conf`.
    pub agent_conf: PathBuf,
    /// The settings from the server, `rudder.json`: the first of these that exists is
    /// read (the Windows agent falls back to its initial policies).
    pub policy_parameters: Vec<PathBuf>,
    /// The server key hashes last pinned, `policy_server_hash`.
    pub stored_pins: PathBuf,
    /// The CA the server certificate is verified against in HTTPS + CA mode,
    /// `policy_server_ca.pem`, written by the policies.
    pub server_ca: PathBuf,
    pub identity: IdentityFiles,
    /// The dedicated HTTPS client certificate and key, `agent-http.cert` and
    /// `agent-http.key`, issued by the user's PKI.
    pub https_client: HttpsClientFiles,
    pub https_client_rule: HttpsClientRule,
}

/// The agent's identity: its key pair and certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityFiles {
    pub private_key: PathBuf,
    /// `None` where the agent keeps no public key file, as on Windows.
    pub public_key: Option<PathBuf>,
    pub certificate: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsClientFiles {
    pub certificate: PathBuf,
    pub key: PathBuf,
}

/// When the agent presents the dedicated HTTPS client certificate instead of its
/// identity: the two agents decide differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpsClientRule {
    /// Whenever the dedicated certificate exists, in any mode (Linux `rudder-client`).
    WhenPresent,
    /// In HTTPS + CA mode, where it is then required; never with pinning (Windows
    /// `Invoke-RudderClient`).
    WithCaValidation,
}

impl AgentFiles {
    /// The paths of a standard installation.
    pub fn standard() -> Self {
        let identity = IdentityFiles {
            private_key: agent_private_key_default_path().to_path_buf(),
            #[cfg(unix)]
            public_key: Some(crate::key::agent_public_key_default_path().to_path_buf()),
            #[cfg(not(unix))]
            public_key: None,
            certificate: agent_certificate_default_path().to_path_buf(),
        };
        #[cfg(unix)]
        return Self {
            node_id: "/opt/rudder/etc/uuid.hive".into(),
            agent_conf: "/opt/rudder/etc/agent.conf".into(),
            policy_parameters: vec!["/var/rudder/cfengine-community/inputs/rudder.json".into()],
            stored_pins: "/var/rudder/lib/ssl/policy_server_hash".into(),
            server_ca: "/var/rudder/lib/ssl/policy_server_ca.pem".into(),
            identity,
            https_client: HttpsClientFiles {
                certificate: "/opt/rudder/etc/ssl/agent-http.cert".into(),
                key: "/opt/rudder/etc/ssl/agent-http.key".into(),
            },
            https_client_rule: HttpsClientRule::WhenPresent,
        };
        #[cfg(windows)]
        {
            let base = Path::new(r"C:\Program Files\Rudder");
            Self {
                node_id: base.join(r"etc\uuid.hive"),
                agent_conf: base.join(r"etc\agent.conf"),
                policy_parameters: vec![
                    base.join(r"policy\rudder.json"),
                    base.join(r"share\initial-policy\rudder.json"),
                ],
                stored_pins: base.join(r"lib\ssl\policy_server_hash"),
                server_ca: base.join(r"lib\ssl\policy_server_ca.pem"),
                identity,
                https_client: HttpsClientFiles {
                    certificate: base.join(r"etc\ssl\agent-http.cert"),
                    key: base.join(r"etc\ssl\agent-http.key"),
                },
                https_client_rule: HttpsClientRule::WithCaValidation,
            }
        }
    }
}

/// Reads the agent's cryptographic configuration, changing nothing.
///
/// Missing or broken identity files are part of the result (see
/// [`AgentConfig::problems`]), so that one does not hide the others. Settings that
/// cannot be read are an error: they decide what the rest means.
pub fn read<B: Backend>(files: &AgentFiles) -> Result<AgentConfig> {
    AgentConfig::read::<B>(files)
}

/// Whether anything is at the path, a symlink included (it is not followed). A path
/// that cannot be checked counts as present, so that reading it reports why.
fn exists(path: &Path) -> bool {
    !matches!(fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
}

/// Every path in `dir`, with the Linux rule, for the tests (Unix only, for their
/// permission helpers).
#[cfg(all(test, unix))]
fn files_in(dir: &Path) -> AgentFiles {
    AgentFiles {
        node_id: dir.join("uuid.hive"),
        agent_conf: dir.join("agent.conf"),
        policy_parameters: vec![dir.join("rudder.json"), dir.join("initial-rudder.json")],
        stored_pins: dir.join("policy_server_hash"),
        server_ca: dir.join("policy_server_ca.pem"),
        identity: IdentityFiles {
            private_key: dir.join("localhost.priv"),
            public_key: Some(dir.join("localhost.pub")),
            certificate: dir.join("agent.cert"),
        },
        https_client: HttpsClientFiles {
            certificate: dir.join("agent-http.cert"),
            key: dir.join("agent-http.key"),
        },
        https_client_rule: HttpsClientRule::WhenPresent,
    }
}
