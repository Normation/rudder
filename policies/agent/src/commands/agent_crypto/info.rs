// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use crate::{
    AgentState, ClientAuthentication, NodeId, Output, OutputArgs, ServerAuthentication, Transport,
    TrustStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use clap::Args;
use rudder_crypto::{
    certificate::CertificateInfo,
    key::rsa::{RsaKeyInfo, RsaPrivateKey, RsaPublicKey},
};
use serde::Serialize;
use std::{
    fmt::{self, Display, Formatter},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Args, Debug)]
pub struct InfoArgs {
    /// JSON format output
    #[arg(long)]
    pub json: bool,

    #[command(flatten)]
    pub output: OutputArgs,
}

pub fn run(state: &AgentState, args: &InfoArgs) -> Result<ExitCode> {
    let info = CryptoInfo::load(state)?;
    let text = if args.json {
        serde_json::to_string_pretty(&info)?
    } else {
        info.to_string()
    };
    Output::new(&args.output).msg(&text);
    Ok(ExitCode::SUCCESS)
}

/// The JSON output is meant for scripts: changing it can break them.
#[derive(Debug, Serialize)]
struct CryptoInfo {
    node_id: Option<NodeId>,
    authentication: Authentication,
    private_key: FileInfo<Key>,
    /// `None` where the agent keeps no public key file.
    public_key: Option<FileInfo<Key>>,
    certificate: FileInfo<Certificate>,
    /// The certificate for HTTPS, when it is not the agent certificate.
    https_certificate: Option<FileInfo<Certificate>>,
}

#[derive(Debug, Serialize)]
struct Authentication {
    transport: Transport,
    server: Server,
    client: Client,
}

/// How the agent authenticates its server over HTTPS.
#[derive(Debug, Serialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Server {
    Pinned {
        key_hashes: Vec<String>,
    },
    Ca {
        /// `None` for the CAs of the system.
        ca_path: Option<PathBuf>,
    },
    None,
}

/// How the agent authenticates itself over HTTPS, without the password.
#[derive(Debug, Serialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum Client {
    Password,
    Certificate,
    None,
}

#[derive(Debug, Serialize)]
struct FileInfo<T> {
    path: PathBuf,
    #[serde(flatten)]
    content: Content<T>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Content<T> {
    Ok(T),
    Missing,
    /// Not readable, not valid, or not safe to use.
    Error {
        error: String,
    },
}

#[derive(Debug, Serialize)]
struct Key {
    algorithm: &'static str,
    size: u32,
    key_hash: String,
    cfengine_digest: Option<String>,
}

#[derive(Debug, Serialize)]
struct Certificate {
    node_id: Option<String>,
    key_hash: String,
    not_before: DateTime<Utc>,
    not_after: DateTime<Utc>,
}

impl CryptoInfo {
    fn load(state: &AgentState) -> Result<Self> {
        let paths = &state.paths;
        let security = state.security_settings()?;
        let https_certificate = state.client_cert().cert_path;
        Ok(Self {
            node_id: state.node_id().load()?,
            authentication: Authentication {
                transport: security.transport,
                server: security.server_authentication.into(),
                client: security.client_authentication.into(),
            },
            private_key: FileInfo::load(&paths.agent_key, |path| {
                Ok(RsaPrivateKey::read(path)?.info()?.into())
            }),
            public_key: paths.agent_public_key.as_deref().map(|path| {
                FileInfo::load(path, |path| Ok(RsaPublicKey::read(path)?.info()?.into()))
            }),
            certificate: FileInfo::load(&paths.agent_cert, Certificate::read),
            https_certificate: (https_certificate != paths.agent_cert)
                .then(|| FileInfo::load(&https_certificate, Certificate::read)),
        })
    }
}

impl From<ServerAuthentication> for Server {
    fn from(server: ServerAuthentication) -> Self {
        match server {
            // Separated as curl expects them
            ServerAuthentication::Pinned(hashes) => Self::Pinned {
                key_hashes: hashes.split(';').map(str::to_string).collect(),
            },
            ServerAuthentication::NotAuthenticated => Self::None,
            ServerAuthentication::CaValidated(TrustStore::System) => Self::Ca { ca_path: None },
            ServerAuthentication::CaValidated(TrustStore::CustomCA(path)) => Self::Ca {
                ca_path: Some(path),
            },
        }
    }
}

impl From<ClientAuthentication> for Client {
    fn from(client: ClientAuthentication) -> Self {
        match client {
            ClientAuthentication::Password(_) => Self::Password,
            ClientAuthentication::NotAuthenticated => Self::None,
            ClientAuthentication::ClientCert(_) => Self::Certificate,
        }
    }
}

impl<T> FileInfo<T> {
    fn load(path: &Path, read: impl FnOnce(&Path) -> Result<T>) -> Self {
        let content = if matches!(path.try_exists(), Ok(false)) {
            Content::Missing
        } else {
            match read(path) {
                Ok(content) => Content::Ok(content),
                Err(e) => Content::Error {
                    error: format!("{e:#}"),
                },
            }
        };
        Self {
            path: path.to_path_buf(),
            content,
        }
    }
}

impl From<RsaKeyInfo> for Key {
    fn from(info: RsaKeyInfo) -> Self {
        Self {
            algorithm: "RSA",
            size: info.size.bits(),
            key_hash: info.public_key_hash.to_string(),
            cfengine_digest: info.cfengine_digest.map(|digest| digest.to_string()),
        }
    }
}

impl Certificate {
    fn read(path: &Path) -> Result<Self> {
        let info = CertificateInfo::read(path)?;
        Ok(Self {
            node_id: info.subject_uid,
            key_hash: info.public_key_hash.to_string(),
            not_before: info.not_before.into(),
            not_after: info.not_after.into(),
        })
    }
}

/// Same layout as `rudder agent info`.
impl Display for CryptoInfo {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let node_id = self.node_id.as_ref().map(NodeId::to_string);
        writeln!(f, "\nAuthentication")?;
        field(f, "Node id", node_id.as_deref().unwrap_or("not configured"))?;
        self.authentication.fmt(f)?;

        let agent_key = match &self.private_key.content {
            Content::Ok(key) => Some(key.key_hash.as_str()),
            _ => None,
        };
        self.private_key
            .section(f, "Private key", |f, key| key.fields(f, agent_key))?;
        if let Some(public_key) = &self.public_key {
            public_key.section(f, "Public key", |f, key| key.fields(f, agent_key))?;
        }
        self.certificate.section(f, "Certificate", |f, cert| {
            cert.fields(f, node_id.as_deref(), agent_key)
        })?;
        if let Some(certificate) = &self.https_certificate {
            // Issued by the user: its key and subject are not expected to be the agent's
            certificate.section(f, "HTTPS certificate", |f, cert| cert.fields(f, None, None))?;
        }
        Ok(())
    }
}

impl Display for Authentication {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let transport = match self.transport {
            Transport::HttpsOnly => "HTTPS only",
            Transport::HttpsAndCfengine => "HTTPS, and the CFEngine protocol for policies",
        };
        field(f, "Transport", transport)?;
        match &self.server {
            Server::Pinned { key_hashes } => {
                field(f, "HTTPS server", "pinned key")?;
                for hash in key_hashes {
                    field(f, "Pinned key hash", hash)?;
                }
            }
            Server::Ca { ca_path: None } => {
                field(f, "HTTPS server", "certificate validated by the system CAs")?
            }
            Server::Ca { ca_path: Some(ca) } => {
                let server = format!("certificate validated by '{}'", ca.display());
                field(f, "HTTPS server", server)?
            }
            Server::None => field(f, "HTTPS server", "not authenticated, no pinned key yet")?,
        }
        let client = match (&self.client, self.transport) {
            (Client::Password, Transport::HttpsAndCfengine) => "shared password",
            (Client::Password, Transport::HttpsOnly) => {
                "shared password, certificate to download policies"
            }
            (Client::Certificate, _) => "certificate",
            (Client::None, _) => "not authenticated, no password received yet",
        };
        field(f, "HTTPS client", client)
    }
}

impl<T> FileInfo<T> {
    fn section(
        &self,
        f: &mut Formatter<'_>,
        title: &str,
        fields: impl FnOnce(&mut Formatter<'_>, &T) -> fmt::Result,
    ) -> fmt::Result {
        writeln!(f, "\n{title}")?;
        field(f, "File", self.path.display())?;
        match &self.content {
            Content::Ok(content) => fields(f, content),
            Content::Missing => field(f, "Status", "missing"),
            Content::Error { error } => field(f, "Error", error),
        }
    }
}

impl Key {
    fn fields(&self, f: &mut Formatter<'_>, agent_key: Option<&str>) -> fmt::Result {
        field(f, "Type", format!("{} {} bits", self.algorithm, self.size))?;
        key_hash(f, &self.key_hash, agent_key)?;
        match &self.cfengine_digest {
            Some(digest) => field(f, "CFEngine key hash", digest),
            None => Ok(()),
        }
    }
}

impl Certificate {
    fn fields(
        &self,
        f: &mut Formatter<'_>,
        node_id: Option<&str>,
        agent_key: Option<&str>,
    ) -> fmt::Result {
        let subject = self.node_id.as_deref();
        let other_node = node_id.is_some() && subject != node_id;
        let mark = if other_node { " (not this node)" } else { "" };
        field(f, "Node id", format!("{}{mark}", subject.unwrap_or("none")))?;
        key_hash(f, &self.key_hash, agent_key)?;
        field(f, "Creation", self.not_before)?;
        field(f, "Expiration", self.not_after)
    }
}

fn key_hash(f: &mut Formatter<'_>, hash: &str, agent_key: Option<&str>) -> fmt::Result {
    let other_key = agent_key.is_some_and(|key| key != hash);
    let mark = if other_key {
        " (not the agent key)"
    } else {
        ""
    };
    field(f, "Key hash", format!("{hash}{mark}"))
}

fn field(f: &mut Formatter<'_>, label: &str, value: impl Display) -> fmt::Result {
    writeln!(f, "{label:>19}: {value}")
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::{
        setup,
        tests::{NODE_ID, new_node},
    };
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::fs;

    fn file<T>(name: &str, content: Content<T>) -> FileInfo<T> {
        FileInfo {
            path: Path::new("/ssl").join(name),
            content,
        }
    }

    fn key(hash: &str) -> Content<Key> {
        Content::Ok(Key {
            algorithm: "RSA",
            size: 4096,
            key_hash: hash.to_string(),
            cfengine_digest: Some("MD5=00".to_string()),
        })
    }

    fn certificate(node_id: Option<&str>, hash: &str) -> Content<Certificate> {
        Content::Ok(Certificate {
            node_id: node_id.map(str::to_string),
            key_hash: hash.to_string(),
            not_before: "2023-03-21T10:00:25Z".parse().unwrap(),
            not_after: "2033-03-18T10:00:25Z".parse().unwrap(),
        })
    }

    fn pinning() -> CryptoInfo {
        CryptoInfo {
            node_id: Some("root".parse().unwrap()),
            authentication: Authentication {
                transport: Transport::HttpsAndCfengine,
                server: ServerAuthentication::Pinned("sha256//A;sha256//B".to_string()).into(),
                client: Client::Password,
            },
            private_key: file("key", key("sha256//K")),
            public_key: Some(file("pub", Content::Missing)),
            certificate: file("cert", certificate(Some("root"), "sha256//K")),
            https_certificate: None,
        }
    }

    /// Nothing is right in the files of the agent.
    fn ca() -> CryptoInfo {
        CryptoInfo {
            authentication: Authentication {
                transport: Transport::HttpsOnly,
                server: Server::Ca {
                    ca_path: Some("/ssl/ca".into()),
                },
                client: Client::Certificate,
            },
            public_key: Some(file("pub", key("sha256//L"))),
            certificate: file("cert", certificate(Some("other"), "sha256//L")),
            https_certificate: Some(file("http", certificate(None, "sha256//H"))),
            ..pinning()
        }
    }

    #[test]
    fn json_format() {
        assert_eq!(
            serde_json::to_value(pinning()).unwrap(),
            json!({
                "node_id": "root",
                "authentication": {
                    "transport": "https_and_cfengine",
                    "server": { "method": "pinned", "key_hashes": ["sha256//A", "sha256//B"] },
                    "client": { "method": "password" },
                },
                "private_key": {
                    "path": "/ssl/key",
                    "status": "ok",
                    "algorithm": "RSA",
                    "size": 4096,
                    "key_hash": "sha256//K",
                    "cfengine_digest": "MD5=00",
                },
                "public_key": { "path": "/ssl/pub", "status": "missing" },
                "certificate": {
                    "path": "/ssl/cert",
                    "status": "ok",
                    "node_id": "root",
                    "key_hash": "sha256//K",
                    "not_before": "2023-03-21T10:00:25Z",
                    "not_after": "2033-03-18T10:00:25Z",
                },
                "https_certificate": null,
            })
        );

        let ca = serde_json::to_value(ca()).unwrap();
        assert_eq!(
            ca["authentication"],
            json!({
                "transport": "https_only",
                "server": { "method": "ca", "ca_path": "/ssl/ca" },
                "client": { "method": "certificate" },
            })
        );
        assert_eq!(ca["https_certificate"]["node_id"], json!(null));

        for (value, expected) in [
            (
                serde_json::to_value(Server::None),
                json!({ "method": "none" }),
            ),
            (
                serde_json::to_value(Server::from(ServerAuthentication::CaValidated(
                    TrustStore::System,
                ))),
                json!({ "method": "ca", "ca_path": null }),
            ),
            (
                serde_json::to_value(Client::None),
                json!({ "method": "none" }),
            ),
            (
                serde_json::to_value(file::<Key>(
                    "key",
                    Content::Error {
                        error: "why".to_string(),
                    },
                )),
                json!({ "path": "/ssl/key", "status": "error", "error": "why" }),
            ),
        ] {
            assert_eq!(value.unwrap(), expected);
        }
    }

    #[test]
    fn human_format() {
        assert_eq!(
            pinning().to_string(),
            "
Authentication
            Node id: root
          Transport: HTTPS, and the CFEngine protocol for policies
       HTTPS server: pinned key
    Pinned key hash: sha256//A
    Pinned key hash: sha256//B
       HTTPS client: shared password

Private key
               File: /ssl/key
               Type: RSA 4096 bits
           Key hash: sha256//K
  CFEngine key hash: MD5=00

Public key
               File: /ssl/pub
             Status: missing

Certificate
               File: /ssl/cert
            Node id: root
           Key hash: sha256//K
           Creation: 2023-03-21 10:00:25 UTC
         Expiration: 2033-03-18 10:00:25 UTC
"
        );
        assert_eq!(
            ca().to_string(),
            "
Authentication
            Node id: root
          Transport: HTTPS only
       HTTPS server: certificate validated by '/ssl/ca'
       HTTPS client: certificate

Private key
               File: /ssl/key
               Type: RSA 4096 bits
           Key hash: sha256//K
  CFEngine key hash: MD5=00

Public key
               File: /ssl/pub
               Type: RSA 4096 bits
           Key hash: sha256//L (not the agent key)
  CFEngine key hash: MD5=00

Certificate
               File: /ssl/cert
            Node id: other (not this node)
           Key hash: sha256//L (not the agent key)
           Creation: 2023-03-21 10:00:25 UTC
         Expiration: 2033-03-18 10:00:25 UTC

HTTPS certificate
               File: /ssl/http
            Node id: none
           Key hash: sha256//H
           Creation: 2023-03-21 10:00:25 UTC
         Expiration: 2033-03-18 10:00:25 UTC
"
        );
    }

    #[test]
    fn works_before_and_after_setup() {
        let (_dir, state) = new_node();
        let info = CryptoInfo::load(&state).unwrap();
        assert!(matches!(info.authentication.server, Server::None));
        assert!(matches!(info.private_key.content, Content::Missing));
        assert!(matches!(info.certificate.content, Content::Missing));

        let quiet = OutputArgs {
            quiet: true,
            no_color: true,
        };
        let _ = setup::run(&state, &quiet).unwrap();
        let info = CryptoInfo::load(&state).unwrap();
        let (Content::Ok(private), Content::Ok(public), Content::Ok(certificate)) = (
            info.private_key.content,
            info.public_key.unwrap().content,
            info.certificate.content,
        ) else {
            panic!("the files cannot be read");
        };
        assert_eq!(private.key_hash, public.key_hash);
        assert_eq!(private.key_hash, certificate.key_hash);
        assert_eq!(certificate.node_id.as_deref(), Some(NODE_ID));
        assert!(info.https_certificate.is_none());
    }

    #[test]
    fn shows_unusable_files_and_no_password() {
        let (_dir, state) = new_node();
        fs::write(&state.paths.agent_key, "garbage").unwrap();
        fs::write(&state.paths.http_cert, "garbage").unwrap();
        fs::write(
            &state.paths.rudder_json,
            r#"{"DAVUSER": "user", "DAVPASSWORD": "secret"}"#,
        )
        .unwrap();
        let info = CryptoInfo::load(&state).unwrap();
        assert!(matches!(info.authentication.client, Client::Password));
        assert!(matches!(info.private_key.content, Content::Error { .. }));
        let https_certificate = info.https_certificate.as_ref().unwrap();
        assert_eq!(https_certificate.path, state.paths.http_cert);
        assert!(matches!(https_certificate.content, Content::Error { .. }));
        for text in [info.to_string(), serde_json::to_string(&info).unwrap()] {
            assert!(!text.contains("secret"), "{text}");
        }
    }
}
