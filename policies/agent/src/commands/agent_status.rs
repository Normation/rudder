// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use crate::{AgentState, Output, OutputArgs, service};
use std::process::ExitCode;

pub fn run(_agent_state: &AgentState, args: &OutputArgs) -> anyhow::Result<ExitCode> {
    let out = Output::new(args);
    for name in [service::SERVERD, service::EXECD] {
        let state = if service::is_enabled(name)? {
            "enabled"
        } else {
            "disabled"
        };
        out.msg(&format!("{name}: {state}"));
    }
    service::status(service::AGENT)
}
