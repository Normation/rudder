// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::agent_stop::StopArgs;
use crate::commands::agent_stop;
use crate::{AgentState, Output, OutputArgs};
use anyhow::Result;
use clap::Args;
use std::process::ExitCode;

#[derive(Args, Debug)]
pub struct DisableArgs {
    /// Stop rudder-agent in addition to disabling it
    #[arg(short = 's')]
    pub stop: bool,
    /// Keep cf-serverd when stopping agent
    #[arg(short = 'k')]
    pub keep_cf_serverd: bool,
    #[command(flatten)]
    pub output: OutputArgs,
}

pub fn run(state: &AgentState, args: &DisableArgs) -> Result<ExitCode> {
    let out = Output::new(&args.output);
    if let Err(e) = state.disable().set() {
        out.error(&format!("Rudder agent could not be disabled: {e:#}"));
        return Ok(ExitCode::FAILURE);
    }
    out.ok("Rudder agent is now disabled.");
    if args.stop {
        let stop_args = StopArgs {
            keep_cf_serverd: args.keep_cf_serverd,
            output: args.output,
        };
        agent_stop::run(state, &stop_args)
    } else {
        Ok(ExitCode::SUCCESS)
    }
}
