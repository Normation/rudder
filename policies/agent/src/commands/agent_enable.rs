// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{AgentState, Output, OutputArgs, commands::agent_start, service};
use anyhow::Result;
use clap::Args;
use std::process::ExitCode;

#[derive(Args, Debug)]
pub struct EnableArgs {
    #[arg(short = 's')]
    pub start: bool,
    #[command(flatten)]
    pub output: OutputArgs,
}

pub fn run(state: &AgentState, args: &EnableArgs) -> Result<ExitCode> {
    let out = Output::new(args.output);
    if let Err(e) = state.disable().unset() {
        out.error(&format!("Rudder agent could not be enabled: {e:#}"));
        return Ok(ExitCode::FAILURE);
    }
    if !args.start {
        out.ok("Rudder agent has been enabled but not started, wait for next cron run");
        return Ok(ExitCode::SUCCESS);
    }
    service::start(service::SERVERD)?;

    out.ok("Rudder agent has been enabled.");
    agent_start::run(state)
}
