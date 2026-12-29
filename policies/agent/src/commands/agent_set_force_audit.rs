// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{AgentState, Output, OutputArgs};
use anyhow::Result;
use std::process::ExitCode;

pub fn run(state: &AgentState, args: &OutputArgs) -> Result<ExitCode> {
    let out = Output::new(args);
    if let Some(fa) = state.force_audit() {
        match fa.set() {
            Ok(_) => {
                out.ok("Rudder agent is now enforced in audit mode.");
                Ok(ExitCode::SUCCESS)
            }
            Err(e) => {
                out.error(&format!(
                    "Rudder agent could not be forced to audit mode: {e:#}"
                ));
                Ok(ExitCode::FAILURE)
            }
        }
    } else {
        out.error("Unsupported feature on this platform");
        Ok(ExitCode::FAILURE)
    }
}
