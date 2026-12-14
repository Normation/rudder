// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The settings that choose the transport mode, from `agent.conf` (local) and
//! `rudder.json` (from the server), read as `rudder-client` (`common.sh`) and
//! `Invoke-RudderClient` read them.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

use super::{
    AgentFiles,
    config::{PinSource, ServerAuthentication, Transport, TrustAnchors},
    exists,
};
use crate::{
    file::{ReadFile, Visibility},
    key::PublicKeyHash,
};

/// `rudder.json` holds every system variable; a few KiB on a node.
const MAX_SETTINGS_SIZE: usize = 1024 * 1024;

pub(super) struct Settings {
    pub(super) transport: Transport,
    pub(super) server_authentication: ServerAuthentication,
}

impl Settings {
    /// A flag set on either side applies: the server can make the agent stricter, and
    /// so can a local setting, which `rudder-client` writes as soon as the server's is
    /// set. Pins from the policies win over the stored ones.
    pub(super) fn read(files: &AgentFiles) -> Result<Self> {
        let local = match read_optional(&files.agent_conf)? {
            Some(file) => text(&file)
                .and_then(LocalSettings::parse)
                .with_context(|| format!("parsing '{}'", files.agent_conf.display()))?,
            None => LocalSettings::default(),
        };
        let policy = match files.policy_parameters.iter().find(|path| exists(path)) {
            Some(path) => {
                let file = read_settings_file(path)?;
                PolicySettings::parse(file.content())
                    .with_context(|| format!("parsing '{}'", path.display()))?
            }
            None => PolicySettings::default(),
        };

        let transport = if local.https_only || policy.https_only {
            Transport::HttpsOnly
        } else {
            Transport::HttpsAndCfengine
        };
        let server_authentication = if local.cert_validation || policy.cert_validation {
            ServerAuthentication::CaValidated(if exists(&files.server_ca) {
                TrustAnchors::File(files.server_ca.clone())
            } else {
                TrustAnchors::SystemStore
            })
        } else if !policy.pins.is_empty() {
            ServerAuthentication::Pinned {
                pins: policy.pins,
                source: PinSource::Policies,
            }
        } else {
            let stored = match read_optional(&files.stored_pins)? {
                Some(file) => text(&file)
                    .and_then(parse_pins)
                    .with_context(|| format!("parsing '{}'", files.stored_pins.display()))?,
                None => vec![],
            };
            if stored.is_empty() {
                ServerAuthentication::NotAuthenticated
            } else {
                ServerAuthentication::Pinned {
                    pins: stored,
                    source: PinSource::Stored,
                }
            }
        };
        Ok(Self {
            transport,
            server_authentication,
        })
    }
}

/// Settings decide how the server is authenticated: whoever can modify them can
/// choose the server.
fn read_settings_file(path: &Path) -> Result<ReadFile> {
    let file = ReadFile::read_up_to(path, MAX_SETTINGS_SIZE)
        .with_context(|| format!("reading '{}'", path.display()))?;
    file.check_access(Visibility::Public)
        .with_context(|| format!("unsafe permissions on '{}'", path.display()))?;
    Ok(file)
}

fn read_optional(path: &Path) -> Result<Option<ReadFile>> {
    exists(path).then(|| read_settings_file(path)).transpose()
}

fn text(file: &ReadFile) -> Result<&str> {
    Ok(std::str::from_utf8(file.content())?)
}

/// `agent.conf`: `key=value` lines.
#[derive(Debug, Default, PartialEq, Eq)]
struct LocalSettings {
    https_only: bool,
    cert_validation: bool,
}

impl LocalSettings {
    /// Other lines, comments included, are not ours to judge and are skipped. A value
    /// that is neither `true` nor `false` is an error: the agents would read it as
    /// `false`, but whoever wrote it meant something.
    fn parse(text: &str) -> Result<Self> {
        let mut https_only = None;
        let mut cert_validation = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let target = match key {
                "https_only" => &mut https_only,
                "cert_validation" => &mut cert_validation,
                _ => continue,
            };
            if target.replace(parse_flag(key, value.trim())?).is_some() {
                // The agents disagree on which one applies.
                bail!("'{key}' is set more than once");
            }
        }
        Ok(Self {
            https_only: https_only.unwrap_or_default(),
            cert_validation: cert_validation.unwrap_or_default(),
        })
    }
}

/// `rudder.json`: one JSON object of system variables, all strings.
#[derive(Debug, Default, PartialEq, Eq)]
struct PolicySettings {
    https_only: bool,
    cert_validation: bool,
    /// Empty in initial policies.
    pins: Vec<PublicKeyHash>,
}

impl PolicySettings {
    fn parse(json: &[u8]) -> Result<Self> {
        let variables: Map<String, Value> = serde_json::from_slice(json)?;
        let flag = |key: &str| match variables.get(key) {
            None => Ok(false),
            Some(Value::String(value)) => parse_flag(key, value),
            Some(Value::Bool(value)) => Ok(*value),
            Some(_) => bail!("'{key}' must be true or false"),
        };
        let pins = match variables.get("POLICY_SERVER_KEY_HASH") {
            None => vec![],
            Some(Value::String(pins)) => parse_pins(pins)?,
            Some(_) => bail!("'POLICY_SERVER_KEY_HASH' must be a string"),
        };
        Ok(Self {
            https_only: flag("POLICY_SERVER_HTTPS_ONLY")?,
            cert_validation: flag("POLICY_SERVER_CERT_VALIDATION")?,
            pins,
        })
    }
}

fn parse_flag(key: &str, value: &str) -> Result<bool> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => bail!("'{key}' must be true or false, not '{value}'"),
    }
}

/// `sha256//<base64>` hashes separated by `;`, as `curl --pinnedpubkey` takes them.
fn parse_pins(pins: &str) -> Result<Vec<PublicKeyHash>> {
    let pins = pins.trim();
    if pins.is_empty() {
        return Ok(vec![]);
    }
    pins.split(';').map(|pin| pin.trim().parse()).collect()
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const PIN: &str = "sha256//QdgYBhJETcbCgKyRibjJVZQCm6mgaXzXKxrziLS5SEQ=";
    const ADDITIONAL_PIN: &str = "sha256//Pxjkq/Qlp02j8Q3ti3M1khEaUTL7Dxcz8sLOfGcg5rQ=";

    #[test]
    fn reads_local_settings() {
        let text = "server=rudder.example.com\n# https_only=false\n[section]\n\
                    https_only = true\ncert_validation=false\n";
        assert_eq!(
            LocalSettings::parse(text).unwrap(),
            LocalSettings {
                https_only: true,
                cert_validation: false,
            }
        );
        assert_eq!(LocalSettings::parse("").unwrap(), LocalSettings::default());
        for invalid in [
            "https_only=yes",
            "cert_validation=true\ncert_validation=true",
        ] {
            assert!(LocalSettings::parse(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn reads_the_settings_from_the_server() {
        // `rudder-core` expected output for a root server with an additional key hash.
        let root = include_bytes!("../../tests/files/rudder.json");
        assert_eq!(
            PolicySettings::parse(root).unwrap(),
            PolicySettings {
                https_only: false,
                cert_validation: false,
                pins: vec![PIN.parse().unwrap(), ADDITIONAL_PIN.parse().unwrap()],
            }
        );
        let strict = format!(
            r#"{{"POLICY_SERVER_HTTPS_ONLY": "true", "POLICY_SERVER_CERT_VALIDATION": true,
                "POLICY_SERVER_KEY_HASH": "{PIN}"}}"#
        );
        assert_eq!(
            PolicySettings::parse(strict.as_bytes()).unwrap(),
            PolicySettings {
                https_only: true,
                cert_validation: true,
                pins: vec![PIN.parse().unwrap()],
            }
        );
        // Initial policies.
        assert_eq!(
            PolicySettings::parse(br#"{"DAVUSER": "rudder"}"#).unwrap(),
            PolicySettings::default()
        );
        for invalid in [
            &br#"{"POLICY_SERVER_HTTPS_ONLY": "yes"}"#[..],
            br#"{"POLICY_SERVER_KEY_HASH": "sha256//"}"#,
            br#"{"POLICY_SERVER_KEY_HASH": ["sha256//"]}"#,
            b"[]",
        ] {
            assert!(
                PolicySettings::parse(invalid).is_err(),
                "{}",
                String::from_utf8_lossy(invalid)
            );
        }
    }
}
