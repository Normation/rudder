use crate::{AgentState, Host, NodeId, OutputArgs, PolicyServer, Proxy};
use anyhow::{Context, Result, bail};
use clap::Args;
use std::ffi::OsString;
use std::process::Command;
use std::str::FromStr;

#[derive(Args, Debug)]
pub struct RudderClientArgs {
    /// Rudder endpoint, example /inventory-updates
    #[arg(short = 'e')]
    pub endpoint: String,

    /// <user:password> Force use and password, take it from rudder.json by default
    #[arg(short = 'u')]
    pub dav_credentials: String,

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

pub struct CurlOutput {}

pub fn get_effective_policy_server_port_and_proxy(
    state: &AgentState,
) -> Result<(PolicyServer, Proxy)> {
    let mut ps: PolicyServer = state.policy_server().load()?.context(
        "No policy server configured, please run 'rudder agent policy-server' and retry",
    )?;
    let mut proxy = Proxy::Disabled;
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

pub struct Request {
    endpoint: String,
}
pub fn call_curl(state: &AgentState, request: &Request) -> Result<CurlOutput> {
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

    let mut curl = Command::new(state.paths.bin_folder.join("curl"));
    curl.args([
        "--tlsv1.3",
        "--location",
        "--fail",
        "--connect-timeout",
        "10",
        "--write-out",
        "{\"output\":%{json}, \"headers\":%{header_json}}",
    ]);
    match proxy {
        Proxy::Disabled => {
            curl.arg("--no-proxy");
        }
        Proxy::Url(s) => {
            curl.args(["--proxy", &s]);
        }
        _ => (),
    };

    todo!()

    //match mode CommunicationMode::new(&state)? {
    //    CommunicationMode::CertPinning {
    //    }
    //}
}
