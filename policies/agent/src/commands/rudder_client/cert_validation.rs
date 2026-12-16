use crate::{AgentState, rudder_client::RudderClientArgs};
use anyhow::{Result, bail};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use tracing::debug;

pub enum TrustStore {
    System,
    CustomCA(PathBuf),
}

impl TrustStore {
    pub fn new(state: &AgentState) -> Self {
        if state.paths.policy_server_ca.exists() {
            TrustStore::CustomCA(state.paths.policy_server_ca.clone())
        } else {
            TrustStore::System
        }
    }
}

pub struct CertValidation {
    trust_store: TrustStore,
    client_cert: ClientCert,
}

pub struct ClientCert {
    cert_path: PathBuf,
    key_path: PathBuf,
}

impl ClientCert {
    pub fn new(state: &AgentState) -> Result<Self> {
        match ClientCert::try_key_cert(&state.paths.http_key, &state.paths.http_cert) {
            Ok(x) => Ok(x),
            Err(_) => {
                debug!(
                    "No HTTP dedicated cert and key found, use the agent key and cert instead to communicate with the policy server"
                );
                ClientCert::try_key_cert(&state.paths.agent_key, &state.paths.agent_cert)
            }
        }
    }

    fn try_key_cert(key: &Path, cert: &Path) -> Result<Self> {
        match (key.exists(), cert.exists()) {
            (true, false) => bail!(
                "An agent communication HTTP key exists in '{}' but no associated certificate could be found in '{}'",
                key.display(),
                cert.display()
            ),
            (false, true) => bail!(
                "An agent communication HTTP certificate exists in '{}' but no associated key could be found in '{}'",
                cert.display(),
                key.display()
            ),
            (false, false) => bail!(
                "No agent communication HTTP certificate or key found in '{}' and '{}'",
                cert.display(),
                key.display()
            ),
            (true, true) => Ok(Self {
                cert_path: cert.to_path_buf(),
                key_path: key.to_path_buf(),
            }),
        }
    }
}

impl CertValidation {
    pub fn new(options: &RudderClientArgs, state: &AgentState) -> Result<Self> {
        if options.dav_credentials.is_some() {
            // Not failing as the inventory is forcing it
            debug!("The rudder client option '-u' has no effect in the cert validated mode")
        }
        if options.use_client_cert {
            // Not failing as the inventory is forcing it
            debug!("The rudder client option '-c' has no effect in cert validated mode")
        }
        let trust_store = TrustStore::new(state);
        let client_cert = ClientCert::new(state)?;
        Ok(Self {
            trust_store,
            client_cert,
        })
    }

    pub fn as_curl_args(&self) -> Vec<&OsStr> {
        let mut args = vec![
            OsStr::new("--cert"),
            &self.client_cert.cert_path.as_os_str(),
            OsStr::new("--key"),
            &self.client_cert.key_path.as_os_str(),
        ];
        match &self.trust_store {
            TrustStore::System => {}
            TrustStore::CustomCA(ca_path) => args.extend(vec![
                OsStr::new("--cacert"),
                &ca_path.as_os_str(),
                OsStr::new("--capath"),
                &ca_path.as_os_str(),
            ]),
        }
        args
    }
}
