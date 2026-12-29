// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{AgentState, CFExecdData, NextRun, Output, OutputArgs};
use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Local, SecondsFormat};
use clap::Args;
use std::fmt;
use std::process::ExitCode;
use tracing::{debug, warn};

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

fn format_date(dt: Option<DateTime<Local>>, now: DateTime<Local>) -> String {
    match dt {
        None => "".to_string(),
        Some(x) => {
            let secs = (x - now).num_seconds();
            let abs = secs.abs();
            let (h, m, s) = (abs / 3600, abs % 3600 / 60, abs % 60);
            let date = x.to_rfc3339_opts(SecondsFormat::Secs, false);

            if secs >= 0 {
                format!("{date} (in {h}h {m}m {s}s)")
            } else {
                format!("{date} ({h}h {m}m {s}s ago)")
            }
        }
    }
}

fn next_runs(state: &AgentState, now: DateTime<Local>) -> Result<NextRun> {
    if state.disable().is_set() {
        return Ok(NextRun::default());
    }
    let Some(path) = &state.paths.cf_execd_data else {
        return Ok(NextRun::default());
    };
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(NextRun::default()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    content.parse::<CFExecdData>()?.next_runs(now)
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
    let out = Output::new(&options.output);
    let now = Local::now();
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

    // Compute next runs
    let next_runs = next_runs(state, now).unwrap_or_else(|e| {
        debug!("Could not compute next runs: {e:#}");
        NextRun::default()
    });

    let next_run = format_date(next_runs.agent, now);
    let next_inventory = format_date(next_runs.inventory, now);

    let force_audit = match state.force_audit() {
        Some(x) if x.is_set() => x.since().map_or("yes".into(), |d| {
            format!("since {}", format_date(Some(d.into()), now))
        }),
        _ => "no".to_string(),
    };
    let config_id = show_param(params.map(|x| x.node_config_id()));

    let last_update = std::fs::metadata(&state.paths.last_update_flag)
        .and_then(|m| m.modified())
        .map(|t| format_date(Some(t.into()), now))
        .unwrap_or_else(|_| "Not updated yet".to_string());
    let last_inventory = std::fs::metadata(&state.paths.last_inventory_flag)
        .and_then(|m| m.modified())
        .map(|t| format_date(Some(t.into()), now))
        .unwrap_or_else(|_| "Not sent yet".to_string());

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
           Next run: {next_run}
     Inventory time: {next_inventory}
  Forced audit mode: {force_audit}
   Configuration id: {config_id}
     Policy updated: {last_update}
     Inventory sent: {last_inventory}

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
