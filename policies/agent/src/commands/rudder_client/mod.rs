// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{
    AgentState, ClientAuthentication, OutputArgs, Proxy, ServerAuthentication, TrustStore,
};
use anyhow::{Context, Result, bail};
use clap::Args;
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::process::Command;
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

/// Apply the command line options to the configured client authentication
fn client_authentication(
    options: &RudderClientArgs,
    state: &AgentState,
    server: &ServerAuthentication,
    configured: ClientAuthentication,
) -> ClientAuthentication {
    if let ServerAuthentication::CaValidated(_) = server {
        if options.dav_credentials.is_some() || options.use_client_cert {
            // Not failing as the inventory is forcing them
            debug!("The rudder client options '-u' and '-c' have no effect in cert validated mode")
        }
        configured
    } else if options.use_client_cert {
        ClientAuthentication::ClientCert(state.client_cert())
    } else if let Some(credentials) = &options.dav_credentials {
        ClientAuthentication::Password(credentials.as_str().into())
    } else {
        configured
    }
}

fn client_authentication_args(client: &ClientAuthentication) -> Result<Vec<&OsStr>> {
    Ok(match client {
        ClientAuthentication::Password(credentials) => vec![
            OsStr::new("--user"),
            OsStr::new(credentials.expose_secret()),
        ],
        ClientAuthentication::NotAuthenticated => vec![],
        ClientAuthentication::ClientCert(client_cert) => {
            client_cert.ensure_exists()?;
            vec![
                OsStr::new("--cert"),
                client_cert.cert_path.as_os_str(),
                OsStr::new("--key"),
                client_cert.key_path.as_os_str(),
            ]
        }
    })
}

fn server_authentication_args(server: &ServerAuthentication) -> Vec<&OsStr> {
    match server {
        // Pinning replaces the validation by a CA
        ServerAuthentication::Pinned(hash) => vec![
            OsStr::new("--pinnedpubkey"),
            OsStr::new(hash),
            OsStr::new("--insecure"),
        ],
        ServerAuthentication::NotAuthenticated => vec![OsStr::new("--insecure")],
        ServerAuthentication::CaValidated(TrustStore::System) => vec![],
        ServerAuthentication::CaValidated(TrustStore::CustomCA(ca_path)) => vec![
            OsStr::new("--cacert"),
            ca_path.as_os_str(),
            // Without it curl also looks in the default trust store
            OsStr::new("--capath"),
            ca_path.as_os_str(),
        ],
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
    let (network, security) = state.client_settings()?;

    let proxy_args = match &network.https_proxy {
        None => vec!["--noproxy", "*"],
        Some(Proxy::Url(url)) => vec!["--proxy", url.as_str()],
        Some(Proxy::System) => vec![],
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
    let client_authentication = client_authentication(
        options,
        state,
        &security.server_authentication,
        security.client_authentication,
    );
    curl.args(client_authentication_args(&client_authentication)?);
    curl.args(server_authentication_args(&security.server_authentication));
    curl.args(&options.curl_args);
    curl.arg(network.url(&options.endpoint));

    // This can log the WebDAV password, which is acceptable at debug level: it is not a strong
    // secret, as it is common to all nodes, and it is being deprecated.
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
