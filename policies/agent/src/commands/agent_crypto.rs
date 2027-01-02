// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

mod info;
mod setup;

use crate::{AgentState, OutputArgs};
use anyhow::Result;
use clap::Subcommand;
use std::process::ExitCode;

#[derive(Subcommand, Debug)]
pub enum CryptoAction {
    /// Display how the agent and its server authenticate each other, and the keys and
    /// certificates of the agent
    Info(info::InfoArgs),

    /// Create the missing keys and certificate of the agent, and repair the existing ones
    Setup(OutputArgs),
}

pub fn run(state: &AgentState, action: &CryptoAction) -> Result<ExitCode> {
    match action {
        CryptoAction::Info(args) => info::run(state, args),
        CryptoAction::Setup(args) => setup::run(state, args),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::{AgentState, Paths};
    use std::{
        fs::{self, Permissions},
        os::unix::fs::PermissionsExt,
    };
    use tempfile::TempDir;

    pub const NODE_ID: &str = "67e00959-ccda-430d-b6c2-ad1f3e89276a";

    /// A node with an id, but no keys yet.
    pub fn new_node() -> (TempDir, AgentState) {
        // Keys are refused in a directory that others can modify, whatever the umask
        let dir = tempfile::Builder::new()
            .permissions(Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let path = |name| dir.path().join(name);
        let state = AgentState::new(Paths {
            node_id: path("uuid.hive"),
            agent_conf: path("agent.conf"),
            rudder_json: path("rudder.json"),
            policy_server_hash: path("policy_server_hash"),
            policy_server_ca: path("policy_server_ca.pem"),
            http_cert: path("agent-http.cert"),
            http_key: path("agent-http.key"),
            agent_cert: path("agent.cert"),
            agent_key: path("localhost.priv"),
            agent_public_key: Some(path("localhost.pub")),
            ..Paths::unix()
        });
        fs::write(&state.paths.node_id, NODE_ID).unwrap();
        (dir, state)
    }
}
