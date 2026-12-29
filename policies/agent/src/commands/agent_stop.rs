// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use crate::{AgentState, Output, OutputArgs, service};
use anyhow::Result;
use clap::Args;
use std::process::ExitCode;

#[derive(Args, Debug)]
pub struct StopArgs {
    /// Keep cf-serverd status
    #[arg(short = 'k')]
    pub keep_cf_serverd: bool,
    #[command(flatten)]
    pub output: OutputArgs,
}

pub fn run(_state: &AgentState, args: &StopArgs) -> Result<ExitCode> {
    let out = Output::new(&args.output);
    let service = if args.keep_cf_serverd {
        service::EXECD
    } else {
        service::AGENT
    };
    service::run_action(&out, service, service::Action::Stop)
}
