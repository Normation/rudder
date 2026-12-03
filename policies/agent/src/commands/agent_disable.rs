// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{AgentState, Output, OutputArgs, service};
use anyhow::Result;
use clap::Args;
use std::process::ExitCode;

#[derive(Args, Debug)]
pub struct DisableArgs {
    #[arg(short = 's')]
    pub stop: bool,
    #[arg(short = 'k')]
    pub keep_cf_serverd: bool,
    #[command(flatten)]
    pub output: OutputArgs,
}

pub fn run(state: &AgentState, args: &DisableArgs) -> Result<ExitCode> {
    let out = Output::new(args.output);
    if let Err(e) = state.disable().unset() {
        out.error(&format!("Rudder agent could not be disabled: {e:#}"));
        return Ok(ExitCode::FAILURE);
    }
    out.ok("Rudder agent is now disabled.");
    if args.stop {
        service::stop(service::EXECD)?;
        out.ok(&format!("service {} stopped", service::EXECD));
    }
    if !args.keep_cf_serverd && std::env::consts::OS == "windows" {
        service::stop(service::SERVERD)?;
        out.ok(&format!("service {} stopped", service::SERVERD));
    }
    Ok(ExitCode::SUCCESS)
}
