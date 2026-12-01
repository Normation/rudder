// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::AgentState;

pub fn run_agent_disable(agent_state: AgentState) -> Result<(), anyhow::Error> {
    agent_state.status().unset()
}
