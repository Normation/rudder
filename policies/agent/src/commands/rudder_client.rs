use crate::{AgentState, Host, NodeId, Output, OutputArgs, PolicyServer, Proxy};
use anyhow::{Context, Result, bail};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_json::{Deserializer, Serializer};
use std::collections::HashMap;
use std::ffi::OsString;
use std::process::{Command, ExitCode};
use std::str::FromStr;
use tracing::debug;

#[derive(Args, Debug)]
pub struct RudderClientArgs {
    /// Rudder endpoint, example /inventory-updates
    #[arg(short = 'e')]
    pub endpoint: String,

    /// <user:password> Force use and password, take it from rudder.json by default
    #[arg(short = 'u')]
    pub dav_credentials: Option<String>,

    /// Use ETag file to avoid redownloading unchanged file
    #[arg(short = 't')]
    pub tag_file: bool,

    /// Use agent certificate for client authentication
    #[arg(short = 'c')]
    pub use_client_cert: bool,

    /// Do not print anything, return the HTTP code
    #[arg(short = 'r')]
    pub http_quiet: bool,

    /// Do not run anything, display the curl command instead
    #[arg(short = 'n')]
    pub dry_run: bool,

    /// JSON format output
    #[arg(long)]
    pub json: bool,

    /// curl options
    #[arg(last = true)]
    pub curl_args: Vec<OsString>,

    #[command(flatten)]
    pub output: OutputArgs,
}

pub enum CommunicationMode {
    CertPinning,
    CertValidation,
    CertValidationWithCustomCA,
}

impl CommunicationMode {
    pub fn new(state: &AgentState) -> Result<Self> {
        let policy_params = state.policy_params().load()?.unwrap();
        let cert_validation = policy_params.cert_validation();
        let server_secure_validation = policy_params.policy_server_secure_validation();
        let mode = match (cert_validation, server_secure_validation) {
            (Some(true), Some(true)) => CommunicationMode::CertValidationWithCustomCA,
            (Some(true), Some(false)) => CommunicationMode::CertValidation,
            (_, _) => CommunicationMode::CertPinning,
        };
        Ok(mode)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HTTPOutput {
    pub http_code: u16,
    #[serde(rename = "exitcode")]
    pub exit_code: u8,
    #[serde(rename = "errormsg")]
    pub error_msg: Option<String>,
    //#[serde(flatten)]
    //pub others: HashMap<String, serde_json::Value>
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurlOutput {
    pub output: HTTPOutput,
    pub headers: HashMap<String, serde_json::Value>,
}

fn get_effective_policy_server_port_and_proxy(
    state: &AgentState,
) -> Result<(PolicyServer, Option<Proxy>)> {
    let mut ps: PolicyServer = state.policy_server().load()?.context(
        "No policy server configured, please run 'rudder agent policy-server' and retry",
    )?;
    let mut proxy = None;
    if let Some(ac) = state.agent_conf().load()? {
        // The server config from agent.conf takes priority
        if let Some(server) = ac.server {
            ps.host = Host::from_str(&server)?;
        }
        // The HTTPS port config from agent.conf takes priority
        if let Some(port) = ac.https_port {
            ps.port = Some(port);
        }
        // Default the HTTPS port to 443
        if ps.port.is_none() {
            ps.port = Some(443);
        }
        // Read proxy
        proxy = ac.https_proxy;
    };
    Ok((ps, proxy))
}

fn get_pinned_hash(state: &AgentState) -> Result<Option<String>> {
    // Read from the policy vars in priority
    match state.policy_params().load()? {
        Some(pp) => Ok(pp.policy_server_key_hash()),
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
                Ok(Some(content.to_string()))
            } else {
                Ok(None)
            }
        }
    }
}

pub fn call_curl(state: &AgentState, request: &RudderClientArgs) -> Result<CurlOutput> {
    // Sanity check
    if request.curl_args.contains(&OsString::from("--output")) {
        bail!("Rudder client does not support the use of '--output' in the 'curl args' option")
    }
    // Build the URL
    let root = NodeId::from_str("root")?;
    let node_id = state
        .node_id()
        .load()?
        .context("No node id configured, please run 'rudder agent check' and retry")?;
    let (mut policy_server, proxy) = get_effective_policy_server_port_and_proxy(&state)?;
    if node_id == root {
        policy_server.host = Host::from_str("127.0.0.1")?;
    }
    let url = if let Some(port) = policy_server.port {
        format!(
            "https://{}:{}{}",
            policy_server.host, port, request.endpoint
        )
    } else {
        format!("https://{}{}", policy_server.host, request.endpoint)
    };

    let mut curl = Command::new("curl");
    //let mut curl = Command::new(state.paths.bin_folder.join("curl"));
    curl.args([
        "--tlsv1.3",
        "--silent",
        "--location",
        "--fail",
        "--connect-timeout",
        "10",
        "--output",
        "NUL",
        "--write-out",
        "{\"output\":%{json}, \"headers\":%{header_json}}",
    ]);
    match proxy {
        None => {
            curl.args(["--noproxy", "*"]);
        }
        Some(Proxy::Url(s)) => {
            curl.args(["--proxy", &s]);
        }
        _ => (),
    };

    let pinned_hash =
        get_pinned_hash(state).context("Could not retrieve the policy server pinned hash")?;
    let policy_params = &state.policy_params().load()?;

    if state.paths.policy_server_ca.exists() {
        curl.args([
            "--capath",
            &state.paths.policy_server_ca.display().to_string(),
            "--cacert",
            &state.paths.policy_server_ca.display().to_string(),
        ]);
    }

    if request.use_client_cert && state.paths.http_cert.exists() {
        curl.args([
            "--cert",
            &state.paths.http_cert.display().to_string(),
            "--key",
            &state.paths.http_key.display().to_string(),
        ]);
    } else if request.use_client_cert {
        curl.args([
            "--cert",
            &state.paths.agent_cert.display().to_string(),
            "--key",
            &state.paths.agent_key.display().to_string(),
        ]);
    } else if let Some(creds) = &request.dav_credentials {
        curl.args(["--user", creds]);
    } else if let Some(pp) = policy_params
        && let (Some(u), Some(p)) = (pp.davuser(), pp.davpassword())
    {
        curl.args(["--user", &format!("{}:{}", u, p)]);
    }
    match CommunicationMode::new(state)? {
        CommunicationMode::CertPinning => {
            match pinned_hash {
                Some(h) => curl.args(["--pinnedpubkey", &h, "--insecure"]),
                None => curl.args(["--insecure"]),
            };
        }
        CommunicationMode::CertValidation | CommunicationMode::CertValidationWithCustomCA => {
            let http_cert = &state.paths.http_cert;
            let http_key = &state.paths.http_key;
            let default_ca = &state.paths.policy_server_ca;
            if !(default_ca.exists() && http_cert.exists() && http_key.exists()) {
                bail!(
                    r#"Rudder agent communication mode set to https_with_cert_validation but some mandatory configuration files are missing.
Make sure the following files are correct:'
  agent HTTP certificate in:    '{}'
  agent HTTP key in:            '{}'
  CA chain path:                '{}'
"#,
                    http_cert.display(),
                    http_key.display(),
                    default_ca.display()
                )
            }
        }
    }

    curl.args([url]);

    debug!("Running curl command:{curl:?}");
    let output = &curl.output().context("Failed to run the curl binary")?;
    debug!("{:#?}", output);
    match serde_json::from_slice::<CurlOutput>(&output.stdout) {
        Ok(x) => Ok(x),
        Err(e) => bail!(
            "The curl command output could not be parsed: {e}\n\
            status: {}\n\
            stdout: {}\n\
            stderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    }
}
