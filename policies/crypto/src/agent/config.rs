// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The model of the agent's cryptographic configuration, as [`super::read`] finds it.

use std::{fmt, path::Path, path::PathBuf};

use anyhow::{Context, Result, bail};

use super::{AgentFiles, HttpsClientRule, exists, settings::Settings};
use crate::{
    backend::Backend,
    certificate::CertificateInfo,
    file::{ReadFile, Visibility},
    key::{
        PublicKeyHash,
        rsa::{KeyFileState, RsaKeyFile, RsaKeyInfo, RsaPrivateKey},
    },
};

/// The agent's cryptographic configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentConfig {
    pub node_id: Found<String>,
    pub transport: Transport,
    pub server_authentication: ServerAuthentication,
    pub identity: Identity,
    pub https_client: HttpsClient,
}

/// What is at a path. Never an error, so that one broken file does not hide the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found<T> {
    Missing,
    /// Unreadable, malformed, or with permissions that let others modify it (or read
    /// it, for a secret). The message says why.
    Invalid(String),
    Valid(T),
}

impl<T> Found<T> {
    pub(super) fn read(path: &Path, read: impl FnOnce(&Path) -> Result<T>) -> Self {
        if !exists(path) {
            return Self::Missing;
        }
        match read(path) {
            Ok(value) => Self::Valid(value),
            Err(e) => Self::Invalid(format!("{e:#}")),
        }
    }

    pub fn valid(&self) -> Option<&T> {
        match self {
            Self::Valid(value) => Some(value),
            Self::Missing | Self::Invalid(_) => None,
        }
    }
}

/// How policies reach the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    /// Policies are copied with the CFEngine protocol (port 5309), where both peers
    /// authenticate with their RSA key, looked up by [`crate::key::rsa::CfengineKeyDigest`].
    /// Everything else uses HTTPS.
    HttpsAndCfengine,
    /// `https_only`: the CFEngine protocol is disabled.
    HttpsOnly,
}

/// How the agent authenticates its server over HTTPS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerAuthentication {
    /// `curl --pinnedpubkey`: the server key must be one of these.
    Pinned {
        pins: Vec<PublicKeyHash>,
        source: PinSource,
    },
    /// Nothing to pin yet (initial policies, nothing stored): the server is not
    /// authenticated, and the agent trusts the key it gets from the first policies.
    NotAuthenticated,
    /// HTTPS + CA mode: the server certificate is verified, hostname included.
    CaValidated(TrustAnchors),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinSource {
    /// `POLICY_SERVER_KEY_HASH` in `rudder.json`.
    Policies,
    /// `policy_server_hash`, kept from earlier policies.
    Stored,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustAnchors {
    /// The CA from the server settings, `policy_server_ca.pem`.
    File(PathBuf),
    /// The system's trust store (Schannel's on Windows).
    SystemStore,
}

/// The agent's key pair and certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub private_key: Found<AgentPrivateKey>,
    /// `None` where the agent keeps no public key file, as on Windows.
    pub public_key: Option<Found<RsaKeyInfo>>,
    pub certificate: Found<CertificateInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPrivateKey {
    pub info: RsaKeyInfo,
    /// Whether [`super::check`] would rewrite the file.
    pub state: KeyFileState,
}

/// The certificate and key the agent presents to its server over HTTPS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpsClient {
    /// The agent certificate and private key.
    Identity,
    /// `agent-http.cert` and `agent-http.key`, issued by the user's PKI. Only their
    /// presence is checked: their content is the user's, passed to curl as is.
    Dedicated {
        certificate_exists: bool,
        key_exists: bool,
    },
}

/// A file of the configuration, as named in a [`Problem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFile {
    NodeId,
    PrivateKey,
    PublicKey,
    Certificate,
    HttpsCertificate,
    HttpsKey,
}

impl fmt::Display for AgentFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NodeId => "node id",
            Self::PrivateKey => "agent private key",
            Self::PublicKey => "agent public key",
            Self::Certificate => "agent certificate",
            Self::HttpsCertificate => "dedicated HTTPS certificate",
            Self::HttpsKey => "dedicated HTTPS key",
        })
    }
}

/// Something in the configuration that is wrong, or not aligned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Missing(AgentFile),
    Invalid(AgentFile, String),
    /// The private key file is encrypted with a legacy passphrase, or readable by
    /// others: [`super::check`] rewrites it.
    PrivateKeyFile(KeyFileState),
    PublicKeyMismatch,
    CertificateKeyMismatch,
    /// The certificate was made for another node id, or for none.
    CertificateNodeIdMismatch,
    ServerNotAuthenticated,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(file) => write!(f, "the {file} is missing"),
            Self::Invalid(file, reason) => write!(f, "the {file} is invalid: {reason}"),
            Self::PrivateKeyFile(KeyFileState::Encrypted(_)) => {
                f.write_str("the agent private key is encrypted with a legacy passphrase")
            }
            Self::PrivateKeyFile(_) => f.write_str("others can read the agent private key"),
            Self::PublicKeyMismatch => {
                f.write_str("the agent public key does not match the private key")
            }
            Self::CertificateKeyMismatch => {
                f.write_str("the agent certificate does not match the private key")
            }
            Self::CertificateNodeIdMismatch => {
                f.write_str("the agent certificate is not for the node id")
            }
            Self::ServerNotAuthenticated => {
                f.write_str("the server is not authenticated: there is no key hash to pin")
            }
        }
    }
}

impl AgentConfig {
    pub(super) fn read<B: Backend>(files: &AgentFiles) -> Result<Self> {
        let Settings {
            transport,
            server_authentication,
        } = Settings::read(files)?;
        let dedicated = match files.https_client_rule {
            HttpsClientRule::WhenPresent => exists(&files.https_client.certificate),
            HttpsClientRule::WithCaValidation => {
                matches!(server_authentication, ServerAuthentication::CaValidated(_))
            }
        };
        let https_client = if dedicated {
            HttpsClient::Dedicated {
                certificate_exists: exists(&files.https_client.certificate),
                key_exists: exists(&files.https_client.key),
            }
        } else {
            HttpsClient::Identity
        };
        let identity = Identity {
            private_key: Found::read(&files.identity.private_key, |path| {
                let repairable = RsaPrivateKey::<B>::read_repairable(path)?;
                Ok(AgentPrivateKey {
                    info: repairable.key.info()?,
                    state: repairable.state,
                })
            }),
            public_key: files
                .identity
                .public_key
                .as_deref()
                .map(|path| Found::read(path, read_public_key::<B>)),
            certificate: Found::read(&files.identity.certificate, CertificateInfo::read::<B>),
        };
        Ok(Self {
            node_id: Found::read(&files.node_id, read_node_id),
            transport,
            server_authentication,
            identity,
            https_client,
        })
    }

    /// What is wrong, or not aligned: an empty list means the agent can work.
    pub fn problems(&self) -> Vec<Problem> {
        let mut problems = vec![];
        let mut found = |file, found: &Found<_>| match found {
            Found::Missing => problems.push(Problem::Missing(file)),
            Found::Invalid(reason) => problems.push(Problem::Invalid(file, reason.clone())),
            Found::Valid(()) => {}
        };
        found(AgentFile::NodeId, &self.node_id.as_unit());
        found(AgentFile::PrivateKey, &self.identity.private_key.as_unit());
        if let Some(public_key) = &self.identity.public_key {
            found(AgentFile::PublicKey, &public_key.as_unit());
        }
        found(AgentFile::Certificate, &self.identity.certificate.as_unit());
        if let HttpsClient::Dedicated {
            certificate_exists,
            key_exists,
        } = self.https_client
        {
            if !certificate_exists {
                problems.push(Problem::Missing(AgentFile::HttpsCertificate));
            }
            if !key_exists {
                problems.push(Problem::Missing(AgentFile::HttpsKey));
            }
        }

        if let Some(key) = self.identity.private_key.valid() {
            if key.state != KeyFileState::Correct {
                problems.push(Problem::PrivateKeyFile(key.state));
            }
            let hash = key.info.public_key_hash;
            let public_key = self.identity.public_key.as_ref().and_then(Found::valid);
            if public_key.is_some_and(|public| public.public_key_hash != hash) {
                problems.push(Problem::PublicKeyMismatch);
            }
            let certificate = self.identity.certificate.valid();
            if certificate.is_some_and(|certificate| certificate.public_key_hash != hash) {
                problems.push(Problem::CertificateKeyMismatch);
            }
        }
        if let (Some(certificate), Some(node_id)) =
            (self.identity.certificate.valid(), self.node_id.valid())
            && certificate.subject_uid.as_ref() != Some(node_id)
        {
            problems.push(Problem::CertificateNodeIdMismatch);
        }
        if self.server_authentication == ServerAuthentication::NotAuthenticated {
            problems.push(Problem::ServerNotAuthenticated);
        }
        problems
    }
}

impl<T> Found<T> {
    fn as_unit(&self) -> Found<()> {
        match self {
            Self::Missing => Found::Missing,
            Self::Invalid(reason) => Found::Invalid(reason.clone()),
            Self::Valid(_) => Found::Valid(()),
        }
    }
}

/// A private key at the public key path is invalid here; [`super::check`] tells it
/// apart, as it must not overwrite it.
fn read_public_key<B: Backend>(path: &Path) -> Result<RsaKeyInfo> {
    match RsaKeyFile::read::<B>(path)? {
        RsaKeyFile::Public(info) => Ok(info),
        RsaKeyFile::Private(_) | RsaKeyFile::EncryptedPrivate => {
            bail!("it holds a private key")
        }
    }
}

/// `uuid.hive`: the node id, alone. Whoever can modify it chooses the id the agent
/// certificate is made for.
pub(super) fn read_node_id(path: &Path) -> Result<String> {
    let file = ReadFile::read(path)
        .with_context(|| format!("reading node id file '{}'", path.display()))?;
    file.check_access(Visibility::Public)
        .with_context(|| format!("unsafe permissions on node id file '{}'", path.display()))?;
    let node_id = std::str::from_utf8(file.content())
        .with_context(|| format!("parsing node id file '{}'", path.display()))?
        .trim();
    if node_id.is_empty() || node_id.contains(char::is_whitespace) {
        bail!(
            "node id file '{}' does not hold one node id",
            path.display()
        );
    }
    Ok(node_id.to_owned())
}

#[cfg(all(test, unix))]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, sync::LazyLock};

    use openssl::rsa::Rsa;
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::{
        agent::{AgentFiles, check, files_in, read},
        certificate::AgentCertificate,
    };

    const NODE: &str = "67e00959-ccda-430d-b6c2-ad1f3e89276a";
    const PIN: &str = "sha256//QdgYBhJETcbCgKyRibjJVZQCm6mgaXzXKxrziLS5SEQ=";
    const STORED_PIN: &str = "sha256//Pxjkq/Qlp02j8Q3ti3M1khEaUTL7Dxcz8sLOfGcg5rQ=";

    static KEY: LazyLock<Vec<u8>> =
        LazyLock::new(|| Rsa::generate(2048).unwrap().private_key_to_pem().unwrap());

    fn key<B: Backend>() -> RsaPrivateKey<B> {
        RsaPrivateKey::<B>::from_pem(&KEY).unwrap()
    }

    fn write(path: &Path, content: &str, mode: u32) {
        fs::write(path, content).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn policy_settings(cert_validation: bool, pins: &str) -> String {
        format!(
            r#"{{"POLICY_SERVER_CERT_VALIDATION": "{cert_validation}",
                "POLICY_SERVER_KEY_HASH": "{pins}"}}"#
        )
    }

    fn pinned(pin: &str, source: PinSource) -> ServerAuthentication {
        ServerAuthentication::Pinned {
            pins: vec![pin.parse().unwrap()],
            source,
        }
    }

    fn reads_an_empty_configuration<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let config = read::<B>(&files_in(dir.path())).unwrap();
        assert_eq!(
            config,
            AgentConfig {
                node_id: Found::Missing,
                transport: Transport::HttpsAndCfengine,
                server_authentication: ServerAuthentication::NotAuthenticated,
                identity: Identity {
                    private_key: Found::Missing,
                    public_key: Some(Found::Missing),
                    certificate: Found::Missing,
                },
                https_client: HttpsClient::Identity,
            }
        );
        assert_eq!(
            config.problems(),
            [
                Problem::Missing(AgentFile::NodeId),
                Problem::Missing(AgentFile::PrivateKey),
                Problem::Missing(AgentFile::PublicKey),
                Problem::Missing(AgentFile::Certificate),
                Problem::ServerNotAuthenticated,
            ]
        );
    }

    fn resolves_how_the_server_is_authenticated<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let files = files_in(dir.path());
        let server_authentication = || read::<B>(&files).unwrap().server_authentication;

        write(&files.stored_pins, &format!("{STORED_PIN}\n"), 0o644);
        assert_eq!(
            server_authentication(),
            pinned(STORED_PIN, PinSource::Stored)
        );
        // The initial policies' parameters, when there are no others.
        write(
            &files.policy_parameters[1],
            &policy_settings(false, PIN),
            0o644,
        );
        assert_eq!(server_authentication(), pinned(PIN, PinSource::Policies));
        write(
            &files.policy_parameters[0],
            &policy_settings(false, ""),
            0o644,
        );
        assert_eq!(
            server_authentication(),
            pinned(STORED_PIN, PinSource::Stored)
        );

        // Either side can turn CA validation on.
        write(
            &files.policy_parameters[0],
            &policy_settings(true, PIN),
            0o644,
        );
        assert_eq!(
            server_authentication(),
            ServerAuthentication::CaValidated(TrustAnchors::SystemStore)
        );
        write(
            &files.policy_parameters[0],
            &policy_settings(false, PIN),
            0o644,
        );
        write(
            &files.agent_conf,
            "cert_validation=true\nhttps_only=true\n",
            0o644,
        );
        write(&files.server_ca, "CA", 0o644);
        let config = read::<B>(&files).unwrap();
        assert_eq!(
            config.server_authentication,
            ServerAuthentication::CaValidated(TrustAnchors::File(files.server_ca.clone()))
        );
        assert_eq!(config.transport, Transport::HttpsOnly);
    }

    fn follows_each_agent_for_the_https_client<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = files_in(dir.path());
        let https_client = |files: &AgentFiles| read::<B>(files).unwrap().https_client;

        // Linux: the certificate's presence decides, in any mode.
        assert_eq!(https_client(&files), HttpsClient::Identity);
        write(&files.https_client.certificate, "not even parsed", 0o644);
        assert_eq!(
            https_client(&files),
            HttpsClient::Dedicated {
                certificate_exists: true,
                key_exists: false,
            }
        );

        // Windows: the mode decides, and then both files are required.
        files.https_client_rule = HttpsClientRule::WithCaValidation;
        assert_eq!(https_client(&files), HttpsClient::Identity);
        fs::remove_file(&files.https_client.certificate).unwrap();
        write(&files.agent_conf, "cert_validation=true\n", 0o644);
        let config = read::<B>(&files).unwrap();
        assert_eq!(
            config.https_client,
            HttpsClient::Dedicated {
                certificate_exists: false,
                key_exists: false,
            }
        );
        let problems = config.problems();
        assert!(problems.contains(&Problem::Missing(AgentFile::HttpsCertificate)));
        assert!(problems.contains(&Problem::Missing(AgentFile::HttpsKey)));
    }

    fn finds_what_is_not_aligned<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let files = files_in(dir.path());
        write(&files.node_id, NODE, 0o644);
        write(&files.stored_pins, STORED_PIN, 0o644);
        check::<B>(&files).unwrap();
        assert_eq!(read::<B>(&files).unwrap().problems(), []);

        let identity = &files.identity;
        let private_key = fs::read(&identity.private_key).unwrap();
        fs::set_permissions(&identity.private_key, fs::Permissions::from_mode(0o640)).unwrap();
        let public_key = identity.public_key.as_ref().unwrap();
        fs::remove_file(public_key).unwrap();
        key::<B>().write_public(public_key).unwrap();
        fs::remove_file(&identity.certificate).unwrap();
        AgentCertificate::<B>::create(&key::<B>(), "root")
            .unwrap()
            .write(&identity.certificate)
            .unwrap();
        assert_eq!(
            read::<B>(&files).unwrap().problems(),
            [
                Problem::PrivateKeyFile(KeyFileState::ReadableByOthers),
                Problem::PublicKeyMismatch,
                Problem::CertificateKeyMismatch,
                Problem::CertificateNodeIdMismatch,
            ]
        );

        // A private key where the public key belongs.
        fs::remove_file(public_key).unwrap();
        fs::write(public_key, &private_key).unwrap();
        fs::set_permissions(public_key, fs::Permissions::from_mode(0o600)).unwrap();
        let config = read::<B>(&files).unwrap();
        let Some(Found::Invalid(reason)) = &config.identity.public_key else {
            panic!("expected an invalid public key");
        };
        assert!(reason.contains("holds a private key"), "{reason}");
    }

    fn refuses_settings_it_cannot_trust_or_understand<B: Backend>() {
        for (content, mode, message) in [
            ("https_only=true\n", 0o666, "unsafe permissions"),
            ("https_only=yes\n", 0o644, "must be true or false"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let files = files_in(dir.path());
            write(&files.agent_conf, content, mode);
            let err = format!("{:#}", read::<B>(&files).unwrap_err());
            assert!(err.contains(message), "{err}");
        }
        let dir = tempfile::tempdir().unwrap();
        let files = files_in(dir.path());
        write(&files.stored_pins, "sha256//", 0o644);
        let err = format!("{:#}", read::<B>(&files).unwrap_err());
        assert!(err.contains("policy_server_hash"), "{err}");
    }

    crate::backend_tests!(
        reads_an_empty_configuration,
        resolves_how_the_server_is_authenticated,
        follows_each_agent_for_the_https_client,
        finds_what_is_not_aligned,
        refuses_settings_it_cannot_trust_or_understand,
    );
}
