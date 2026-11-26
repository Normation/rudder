// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
pub mod cert_pinning;
pub mod cert_validation;

use cert_pinning::CertPinning;
use cert_validation::CertValidation;

use crate::{AgentState, Host, OutputArgs, PolicyServer, Proxy};
use anyhow::{Context, Result, bail};
use clap::Args;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::process::Command;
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
    /// Default HTTPS mode. The server certificate is not CA-validated (--insecure)
    /// and is checked against a pinned public key hash after the first policy download.
    /// The client is not authenticated by default for the first message. It then
    /// use DAV credentials from the policies after the first update.
    /// It can optionally present its node certificate with `-c` or a DAV credentials override using `-u`
    CertPinning(CertPinning),
    /// HTTPS with client cert and server certificate verified by system truststore
    /// The client use a different certificate/key than the node one.
    CertValidation(CertValidation),
    /// HTTPS with client cert and server cert verified by custom rudder distributed CA
    /// The client use a different certificate/key than the node one.
    CertValidationWithCustomCA(CertValidation),
}

impl CommunicationMode {
    pub fn as_curl_args(&self) -> Vec<&OsStr> {
        match self {
            CommunicationMode::CertPinning(cp) => cp.as_curl_args(),
            CommunicationMode::CertValidation(cv)
            | CommunicationMode::CertValidationWithCustomCA(cv) => cv.as_curl_args(),
        }
    }

    pub fn new(options: &RudderClientArgs, state: &AgentState) -> Result<Self> {
        let policy_params = state.policy_params().load()?;
        let cert_validation = if let Some(x) = &policy_params {
            x.policy_server_cert_validation()?
        } else {
            None
        };
        let r = match (cert_validation, state.paths.policy_server_ca.exists()) {
            (Some(true), true) => {
                let cv = CertValidation::new(options, state)?;
                CommunicationMode::CertValidationWithCustomCA(cv)
            }
            (Some(true), false) => {
                let cv = CertValidation::new(options, state)?;
                CommunicationMode::CertValidation(cv)
            }
            (_, _) => {
                let cp = CertPinning::new(options, state, &policy_params)?;
                CommunicationMode::CertPinning(cp)
            }
        };
        Ok(r)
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
) -> Result<(PolicyServer, Option<u16>, Option<Proxy>)> {
    let mut ps: PolicyServer = state.policy_server().load()?.context(
        "No policy server configured, please run 'rudder agent policy-server' and retry",
    )?;
    let mut port: Option<u16> = None;
    let mut proxy = None;
    if let Some(ac) = state.agent_conf().load()? {
        // The server config from agent.conf takes priority
        if let Some(server) = ac.server {
            ps.host = Host::from_str(&server)?;
        }
        // The HTTPS port config from agent.conf is the default
        if let Some(p) = ac.https_port {
            port = Some(p);
        }
        // Read proxy
        proxy = ac.https_proxy;
    };
    if port.is_none()
        && let Some(rudder_json) = state.policy_params().load()?
    {
        port = rudder_json.https_policy_distribution_port()?;
    }
    Ok((ps, port, proxy))
}

pub fn call_curl(state: &AgentState, options: &RudderClientArgs) -> Result<CurlOutput> {
    // Sanity check
    if options.curl_args.contains(&OsString::from("--output")) {
        bail!("Rudder client does not support the use of '--output' in the 'curl args' option")
    }
    // Build the URL
    let node_id = state
        .node_id()
        .load()?
        .context("No node id configured, please run 'rudder agent check' and retry")?;
    let (policy_server, port, proxy) = get_effective_policy_server_port_and_proxy(state)?;
    let url = if let Some(p) = port {
        format!("https://{}:{}{}", policy_server.host, p, options.endpoint)
    } else {
        format!("https://{}{}", policy_server.host, options.endpoint)
    };

    let proxy_args = match &proxy {
        None => {
            vec!["--noproxy", "*"]
        }
        Some(Proxy::Url(s)) => {
            vec!["--proxy", s.as_str()]
        }
        _ => vec![],
    };

    // Build the CLI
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
    if node_id.to_string() == "root" {
        curl.arg("--insecure");
    }
    curl.args(proxy_args);
    curl.args(CommunicationMode::new(options, state)?.as_curl_args());
    curl.args(&options.curl_args);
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
