// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use crate::{AgentState, OutputArgs};
use clap::Args;
use std::process::ExitCode;

#[derive(Args, Debug)]
pub struct RestoreArgs {
    #[command(flatten)]
    pub output: OutputArgs,
}

pub fn run(_state: &AgentState, _options: &RestoreArgs) -> anyhow::Result<ExitCode> {
    unimplemented!();
}
