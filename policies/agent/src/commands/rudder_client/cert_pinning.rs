use crate::{AgentState, PolicyParams, rudder_client::RudderClientArgs};
use anyhow::{Context, Result, bail};
use secrecy::{ExposeSecret, SecretString};
use std::ffi::OsStr;
use std::path::PathBuf;

enum CertPinnedAuth {
    Basic(SecretString),
    ClientCert {
        cert_path: PathBuf,
        key_path: PathBuf,
    },
    // Only used on windows, todo implement in new()
    #[allow(dead_code)]
    ClientCertAndBasic {
        cert_path: PathBuf,
        key_path: PathBuf,
        creds: SecretString,
    },
    NoAuth,
}

impl CertPinnedAuth {
    fn new(
        state: &AgentState,
        use_client_cert: bool,
        cli_credentials: &Option<String>,
        policy_params: &Option<PolicyParams>,
    ) -> Result<Self> {
        let auth = match (use_client_cert, cli_credentials, policy_params) {
            // Nothing passed to CLI, no rudder.json
            (false, None, None) => CertPinnedAuth::NoAuth,
            // Nothing passed to CLI, rudder.json
            (false, None, Some(pp)) => {
                if let (Some(u), Some(p)) = (pp.davuser()?, pp.davpassword()?) {
                    CertPinnedAuth::Basic(SecretString::from(format!("{}:{}", u, p)))
                } else {
                    bail!(
                        "No values for DAVPASSWORD and DAVUSER in file '{}', required in Pinned mode",
                        state.paths.rudder_json.display()
                    )
                }
            }
            // Credentials passed to CLI
            (false, Some(c), _) => CertPinnedAuth::Basic(SecretString::from(c.to_string())),
            // -c passed to CLI
            (true, _, _) => {
                let (cert_path, key_path) = if use_client_cert && state.paths.http_cert.exists() {
                    (state.paths.http_cert.clone(), state.paths.http_key.clone())
                } else {
                    (
                        state.paths.agent_cert.clone(),
                        state.paths.agent_key.clone(),
                    )
                };
                CertPinnedAuth::ClientCert {
                    cert_path,
                    key_path,
                }
            }
        };
        Ok(auth)
    }

    fn as_curl_args(&self) -> Vec<&OsStr> {
        match self {
            CertPinnedAuth::Basic(creds) => {
                vec![OsStr::new("--user"), OsStr::new(creds.expose_secret())]
            }
            CertPinnedAuth::ClientCert {
                cert_path,
                key_path,
            } => vec![
                OsStr::new("--cert"),
                cert_path.as_os_str(),
                OsStr::new("--key"),
                key_path.as_os_str(),
            ],
            CertPinnedAuth::ClientCertAndBasic {
                cert_path,
                key_path,
                creds,
            } => vec![
                OsStr::new("--user"),
                OsStr::new(creds.expose_secret()),
                OsStr::new("--cert"),
                cert_path.as_os_str(),
                OsStr::new("--key"),
                key_path.as_os_str(),
            ],
            CertPinnedAuth::NoAuth => vec![],
        }
    }
}

pub struct CertPinning {
    pinned_hash: Option<String>,
    auth: CertPinnedAuth,
}

impl CertPinning {
    pub fn new(
        request: &RudderClientArgs,
        state: &AgentState,
        policy_params: &Option<PolicyParams>,
    ) -> Result<Self> {
        // Read from the policy vars in priority
        let pinned_hash = match policy_params {
            Some(pp) => pp.policy_server_key_hash()?.map(String::from),
            // If the policy parameter file is not found, try the pinned hash file instead
            None => {
                if state.paths.policy_server_hash.exists() {
                    let hash_file = &state.paths.policy_server_hash;
                    let raw = std::fs::read_to_string(hash_file).with_context(|| {
                        format!(
                            "Could not read policy server hash file '{}'",
                            hash_file.display()
                        )
                    })?;
                    let content = raw.trim();
                    Some(content.to_string())
                } else {
                    None
                }
            }
        };
        // Identify the communication sub mode
        let auth = CertPinnedAuth::new(
            state,
            request.use_client_cert,
            &request.dav_credentials,
            policy_params,
        )?;
        Ok(Self { pinned_hash, auth })
    }

    pub fn as_curl_args(&self) -> Vec<&OsStr> {
        let mut args = self.auth.as_curl_args();
        if let Some(ph) = &self.pinned_hash {
            args.extend(vec![
                OsStr::new("--pinnedpubkey"),
                OsStr::new(ph),
                OsStr::new("--insecure"),
            ]);
        } else {
            args.extend(vec![OsStr::new("--insecure")]);
        }
        args
    }
}
