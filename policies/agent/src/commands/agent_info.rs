// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{AgentState, Output, OutputArgs};
use anyhow::{Result, anyhow};
use clap::Args;
use std::fmt;
use std::process::ExitCode;
use tracing::warn;

#[derive(Args, Debug)]
pub struct InfoArgs {
    #[command(flatten)]
    pub output: OutputArgs,
}

fn show<T: fmt::Display>(v: Option<T>) -> String {
    match v {
        None => "".to_string(),
        Some(x) => format!("{x}"),
    }
}

/// For rudder.json values: `None` when the file is missing, otherwise the
/// accessor's result. A malformed value is displayed, not fatal.
fn show_param<T: fmt::Display>(v: Option<Result<Option<T>>>) -> String {
    match v {
        None | Some(Ok(None)) => "".to_string(),
        Some(Ok(Some(x))) => format!("{x}"),
        Some(Err(e)) => format!("<invalid: {e:#}>"),
    }
}

pub fn run(state: &AgentState, options: &InfoArgs) -> Result<ExitCode, anyhow::Error> {
    let out = Output::new(options.output);
    let policy_params = state.policy_params().load()?;
    if policy_params.is_none() {
        warn!("The policy parameters seems empty. Please run `rudder agent update`");
    }
    let params = policy_params.as_ref();
    let build_info = state.build_info().load()?;
    if build_info.is_none() {
        warn!("The build info file seems empty. Try to reinstall the rudder-agent package");
    }

    // Template values
    let hostname = hostname::get()?
        .into_string()
        .map_err(|_| anyhow!("Non-UTF8 hostname"))?;
    let uuid = show(state.node_id().load()?);
    let policy_server = show(state.policy_server().load()?);
    let roles = show_param(params.map(|x| x.node_kind()));
    let version = show(build_info.as_ref().and_then(|x| x.version()));
    let msi_version = show(build_info.as_ref().and_then(|x| x.msi_version()));

    let status = if state.disable().is_set() {
        if let Some(since) = state.disable().since() {
            &format!("disabled since {}", since)
        } else {
            "disabled"
        }
    } else {
        "enabled"
    };
    let report_mode = show_param(params.map(|x| x.report_mode()));
    let run_interval = show_param(params.map(|x| x.run_interval()));

    let result = format!(
        r#"
General
           Hostname: {hostname}
               UUID: {uuid}
      Policy server: {policy_server}
               Role: {roles}
            Version: {version}
        MSI Version: {msi_version}

Policies
             Status: {status}
        Report mode: {report_mode}
       Run interval: {run_interval} min
           Next run: 2026-12-15 15:06:24+0100
     Inventory time: 2026-12-15 03:21:24+0100
  Forced audit mode: no
   Configuration id: 20261214-235956-b1ae65b4
     Policy updated: 2026-12-15 15:01:23+0100
     Inventory sent: 2026-12-15 02:41:44+0100

Key/Certificate
           Key hash: MD5=e1ba465df56c89e26e7fafbd66739cae
           Key hash: sha256//aZyxA3YbwmtcsF6hag3dTZOLQB+p1mw3t/GSdnE0Cb8=
  Cert. fingerprint: 6F:AE:A6:89:3C:C1:79:C7:C9:63:BB:D3:E1:38:D4:75:75:1C:B6:A9
        Key pinning: full
     Cert. creation: 2020-04-22 11:47:54+0200
   Cert. expiration: 2030-04-20 11:47:54+0200

"#
    );
    out.msg(&result);
    Ok(ExitCode::SUCCESS)
}
