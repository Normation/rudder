// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use crate::{
    config::{AgentConf, PolicyParams},
    paths::Paths,
};
use anyhow::{Context, Result, bail};
use secrecy::SecretString;
use serde::Serialize;
use std::{fs, path::PathBuf};

/// How the communication between the agent and its policy server is secured
#[derive(Debug, Clone)]
pub struct SecuritySettings {
    pub transport: Transport,
    pub server_authentication: ServerAuthentication,
    pub client_authentication: ClientAuthentication,
}

/// How policies reach the agent
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    /// Policies are copied with the CFEngine protocol, everything else uses HTTPS
    HttpsAndCfengine,
    /// The CFEngine protocol is disabled
    HttpsOnly,
}

/// How the agent authenticates its server over HTTPS
#[derive(Debug, Clone, PartialEq)]
pub enum ServerAuthentication {
    /// The server key must match, in the format of `curl --pinnedpubkey`
    Pinned(String),
    /// Nothing to pin yet: the key is trusted on first use
    NotAuthenticated,
    CaValidated(TrustStore),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TrustStore {
    System,
    /// CA distributed by Rudder
    CustomCA(PathBuf),
}

/// How the agent authenticates itself to its server over HTTPS
#[derive(Debug, Clone)]
pub enum ClientAuthentication {
    /// `user:password`, sent by the server in the policies
    Password(SecretString),
    /// No password received yet
    NotAuthenticated,
    /// Always used when the server is validated by a CA
    ClientCert(ClientCert),
}

/// The certificate and key the agent can present to its server
#[derive(Debug, Clone, PartialEq)]
pub struct ClientCert {
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
}

impl SecuritySettings {
    /// A flag set on either side applies: both the server and the local configuration can make
    /// the agent stricter, none can relax the other.
    pub(super) fn resolve(
        paths: &Paths,
        conf: &AgentConf,
        params: Option<&PolicyParams>,
    ) -> Result<Self> {
        let (server_https_only, server_cert_validation, server_pin, password) = match params {
            Some(params) => (
                params.policy_server_https_only()?.unwrap_or(false),
                params.policy_server_cert_validation()?.unwrap_or(false),
                params.policy_server_key_hash()?,
                params.davuser()?.zip(params.davpassword()?),
            ),
            None => (false, false, None, None),
        };
        // The Windows agent has no CFEngine transport.
        let https_only = cfg!(windows) || server_https_only || conf.https_only;
        let cert_validation = server_cert_validation || conf.cert_validation;

        Ok(Self {
            transport: if https_only {
                Transport::HttpsOnly
            } else {
                Transport::HttpsAndCfengine
            },
            server_authentication: if cert_validation {
                ServerAuthentication::CaValidated(TrustStore::find(paths))
            } else if let Some(pin) = server_pin {
                ServerAuthentication::Pinned(pin.to_string())
            } else if let Some(pin) = stored_pin(paths)? {
                ServerAuthentication::Pinned(pin)
            } else {
                ServerAuthentication::NotAuthenticated
            },
            client_authentication: if cert_validation {
                ClientAuthentication::ClientCert(ClientCert::find(paths))
            } else if let Some((user, password)) = password {
                ClientAuthentication::Password(format!("{user}:{password}").into())
            } else {
                ClientAuthentication::NotAuthenticated
            },
        })
    }
}

/// The pin kept from earlier policies or set by `rudder agent policy-server -t`
fn stored_pin(paths: &Paths) -> Result<Option<String>> {
    let file = &paths.policy_server_hash;
    if !file.exists() {
        return Ok(None);
    }
    let content = fs::read_to_string(file).with_context(|| {
        format!(
            "Could not read policy server hash file '{}'",
            file.display()
        )
    })?;
    let pin = content.trim();
    if pin.is_empty() {
        bail!("The policy server hash file '{}' is empty", file.display())
    }
    Ok(Some(pin.to_string()))
}

impl TrustStore {
    fn find(paths: &Paths) -> Self {
        if paths.policy_server_ca.exists() {
            Self::CustomCA(paths.policy_server_ca.clone())
        } else {
            Self::System
        }
    }
}

impl ClientCert {
    /// The dedicated HTTP certificate when there is one, the agent certificate otherwise
    pub(super) fn find(paths: &Paths) -> Self {
        let (cert, key) = if paths.http_cert.exists() {
            (&paths.http_cert, &paths.http_key)
        } else {
            (&paths.agent_cert, &paths.agent_key)
        };
        Self {
            cert_path: cert.clone(),
            key_path: key.clone(),
        }
    }

    /// To call before using it, as not all requests need a client certificate
    pub fn ensure_exists(&self) -> Result<()> {
        for file in [&self.cert_path, &self.key_path] {
            if !file.exists() {
                bail!(
                    "Missing file '{}', required to authenticate to the policy server",
                    file.display()
                )
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use secrecy::ExposeSecret;
    use std::path::Path;

    const CA_LOCAL: Option<&str> = Some("cert_validation=true");
    const CA_SERVER: Option<&str> = Some(r#"{"POLICY_SERVER_CERT_VALIDATION": "true"}"#);
    const PIN_SERVER: Option<&str> =
        Some(r#"{"POLICY_SERVER_CERT_VALIDATION": "false", "POLICY_SERVER_KEY_HASH": "server"}"#);
    const NO_PIN_SERVER: Option<&str> = Some(r#"{"POLICY_SERVER_KEY_HASH": ""}"#);

    fn paths_in(dir: &Path) -> Paths {
        Paths {
            policy_server_hash: dir.join("hash"),
            policy_server_ca: dir.join("ca.pem"),
            agent_cert: dir.join("agent.cert"),
            agent_key: dir.join("agent.key"),
            http_cert: dir.join("http.cert"),
            http_key: dir.join("http.key"),
            ..Paths::unix()
        }
    }

    fn resolve(paths: &Paths, conf: Option<&str>, params: Option<&str>) -> SecuritySettings {
        let conf: AgentConf = conf.map(|c| c.parse().unwrap()).unwrap_or_default();
        let params: Option<PolicyParams> = params.map(|p| p.parse().unwrap());
        SecuritySettings::resolve(paths, &conf, params.as_ref()).unwrap()
    }

    fn pinned(pin: &str) -> ServerAuthentication {
        ServerAuthentication::Pinned(pin.to_string())
    }

    #[rstest]
    #[case::nothing(None, None, None, ServerAuthentication::NotAuthenticated)]
    #[case::stored_pin(None, None, Some("stored\n"), pinned("stored"))]
    #[case::server_pin_first(None, PIN_SERVER, Some("stored"), pinned("server"))]
    #[case::stored_pin_when_the_server_has_none(
        None,
        NO_PIN_SERVER,
        Some("stored"),
        pinned("stored")
    )]
    #[case::ca_from_server(
        None,
        CA_SERVER,
        Some("stored"),
        ServerAuthentication::CaValidated(TrustStore::System)
    )]
    #[case::ca_from_conf(
        CA_LOCAL,
        None,
        Some("stored"),
        ServerAuthentication::CaValidated(TrustStore::System)
    )]
    #[case::server_cannot_relax_the_conf(
        CA_LOCAL,
        PIN_SERVER,
        None,
        ServerAuthentication::CaValidated(TrustStore::System)
    )]
    fn resolves_the_server_authentication(
        #[case] conf: Option<&str>,
        #[case] params: Option<&str>,
        #[case] stored_pin: Option<&str>,
        #[case] expected: ServerAuthentication,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        if let Some(pin) = stored_pin {
            fs::write(&paths.policy_server_hash, pin).unwrap();
        }
        assert_eq!(
            resolve(&paths, conf, params).server_authentication,
            expected
        );
    }

    #[test]
    fn uses_the_custom_ca() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        fs::write(&paths.policy_server_ca, "").unwrap();
        assert_eq!(
            resolve(&paths, CA_LOCAL, None).server_authentication,
            ServerAuthentication::CaValidated(TrustStore::CustomCA(paths.policy_server_ca.clone()))
        );
    }

    #[test]
    fn refuses_an_empty_stored_pin() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths_in(dir.path());
        fs::write(&paths.policy_server_hash, "\n").unwrap();
        assert!(SecuritySettings::resolve(&paths, &AgentConf::default(), None).is_err());
    }

    #[cfg(windows)]
    const DEFAULT_TRANSPORT: Transport = Transport::HttpsOnly;
    #[cfg(not(windows))]
    const DEFAULT_TRANSPORT: Transport = Transport::HttpsAndCfengine;

    #[rstest]
    #[case::no_file(None, None, DEFAULT_TRANSPORT)]
    #[case::both_false(
        Some("https_only=false"),
        Some(r#"{"POLICY_SERVER_HTTPS_ONLY": "false"}"#),
        DEFAULT_TRANSPORT
    )]
    #[case::local(Some("https_only=true"), None, Transport::HttpsOnly)]
    #[case::server(
        Some("https_only=false"),
        Some(r#"{"POLICY_SERVER_HTTPS_ONLY": "true"}"#),
        Transport::HttpsOnly
    )]
    fn resolves_the_transport(
        #[case] conf: Option<&str>,
        #[case] params: Option<&str>,
        #[case] expected: Transport,
    ) {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            resolve(&paths_in(dir.path()), conf, params).transport,
            expected
        );
    }

    #[rstest]
    #[case::agent(&["agent.cert", "agent.key"], "agent", true)]
    #[case::dedicated(&["agent.cert", "agent.key", "http.cert", "http.key"], "http", true)]
    #[case::dedicated_key_alone(&["agent.cert", "agent.key", "http.key"], "agent", true)]
    #[case::dedicated_without_key(&["agent.cert", "agent.key", "http.cert"], "http", false)]
    #[case::nothing(&[], "agent", false)]
    fn selects_the_client_certificate(
        #[case] files: &[&str],
        #[case] name: &str,
        #[case] exists: bool,
    ) {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            fs::write(dir.path().join(file), "").unwrap();
        }
        let client_cert = ClientCert::find(&paths_in(dir.path()));
        assert_eq!(
            client_cert,
            ClientCert {
                cert_path: dir.path().join(format!("{name}.cert")),
                key_path: dir.path().join(format!("{name}.key")),
            }
        );
        assert_eq!(client_cert.ensure_exists().is_ok(), exists);
    }

    #[rstest]
    #[case::no_policies(None, None)]
    #[case::password(
        Some(r#"{"DAVUSER": "user", "DAVPASSWORD": "pass"}"#),
        Some("user:pass")
    )]
    #[case::user_alone(Some(r#"{"DAVUSER": "user"}"#), None)]
    fn authenticates_with_the_password_when_pinning(
        #[case] params: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let password = match resolve(&paths_in(dir.path()), None, params).client_authentication {
            ClientAuthentication::Password(password) => Some(password.expose_secret().to_string()),
            ClientAuthentication::NotAuthenticated => None,
            ClientAuthentication::ClientCert(_) => panic!("unexpected client certificate"),
        };
        assert_eq!(password.as_deref(), expected);
    }

    #[test]
    fn authenticates_with_the_certificate_when_validating_with_a_ca() {
        let dir = tempfile::tempdir().unwrap();
        let params = Some(r#"{"DAVUSER": "user", "DAVPASSWORD": "pass"}"#);
        assert!(matches!(
            resolve(&paths_in(dir.path()), CA_LOCAL, params).client_authentication,
            ClientAuthentication::ClientCert(_)
        ));
    }
}
