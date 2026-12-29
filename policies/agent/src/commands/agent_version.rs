// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{AgentState, Output, OutputArgs};
use anyhow::Result;
use std::process::ExitCode;

pub fn run(state: &AgentState, args: &OutputArgs) -> Result<ExitCode> {
    let out = Output::new(args);
    let bi = state.build_info().load()?;
    let version = match (bi, std::env::consts::OS) {
        (Some(x), "windows") => x.msi_version(),
        (Some(x), _) => x.version(),
        (None, _) => Some("unknown version".to_string()),
    };
    out.forced_msg(&format!(
        "Rudder agent {}",
        version.as_deref().unwrap_or("unknown version")
    ));
    Ok(ExitCode::SUCCESS)
}
