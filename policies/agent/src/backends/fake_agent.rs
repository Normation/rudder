// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use crate::{AgentConf, AgentStateSnapshot, BuildInfo, NodeId, PolicyParams, Verbosity};
use anyhow::Context;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::str::FromStr;
use tracing::debug;

#[derive(Debug, Clone)]
pub struct FakeAgentConfig {
    pub work_dir: PathBuf,
    pub state_file_path: PathBuf,
    pub verbosity: Verbosity,
    pub library_folder: PathBuf,
    pub report_file_path: PathBuf,
    pub datastate_file_path: PathBuf,
    pub log_file_path: PathBuf,
}

pub trait Agent {
    /// Render the agent-specific standalone code
    fn render(&self) -> Result<String, anyhow::Error>;

    /// Get the filename for the standalone script
    fn standalone_path(&self) -> PathBuf;
    fn directive_path(&self) -> PathBuf;
    fn technique_path(&self) -> PathBuf;

    /// Execute the agent with the standalone script
    fn execute(&self, script_path: &Path) -> Result<Output, anyhow::Error>;

    /// Get the agent configuration
    fn config(&self) -> FakeAgentConfig;
}

/// Common runner for the fake agents
pub struct AgentTestRunner;

impl AgentTestRunner {
    pub fn write_state_file(config: &FakeAgentConfig) -> Result<(), anyhow::Error> {
        let root = config.work_dir.to_path_buf();
        let policy_params: PolicyParams = r#"{
  "AGENT_RUN_INTERVAL": "5",
  "RUDDER_COMPLIANCE_MODE": "enforce",
  "RUDDER_NODE_KIND": "node",
  "RUDDER_REPORT_MODE": "full-compliance",
  "RUDDER_NODE_CONFIG_ID": "test-run"
}"#
        .parse()
        .unwrap();
        let build_info = BuildInfo::from_str(
            r#"
        {
"main_version": "10.0.0",
"rudder_msi_version": "10.0.0.0000000000",
"rudder_version": "10.0.0",
"version": "10.0.0"
}
"#,
        )
        .unwrap();
        let agent_snapshot = AgentStateSnapshot {
            root,
            build_info: Some(build_info),
            policy_params: Some(policy_params),
            agent_conf: AgentConf {
                https_only: true,
                inventory: Some("fusion".to_string()),
                ..Default::default()
            },
            uuid: Some(NodeId::from_str("d3b25067-6e8c-4323-94db-5b1f1c35241a")?),
            policy_server: None,
            disable: false,
        };

        debug!(
            "Writing agent state to {}",
            &config.state_file_path.display()
        );
        fs::write(
            &config.state_file_path,
            serde_json::to_string_pretty(&agent_snapshot)
                .context("Serializing the agent snapshot")?,
        )
        .context(format!(
            "Writing the state file to {}",
            config.state_file_path.display()
        ))?;

        Ok(())
    }

    pub fn run<A: Agent>(agent: &A) -> Result<Output, anyhow::Error> {
        let config = &agent.config();

        // Write state file (common)
        Self::write_state_file(config)?;

        // Render and write standalone script
        let standalone_path = agent.standalone_path();
        debug!("Writing standalone file to {}", &standalone_path.display());

        fs::write(
            &standalone_path,
            agent
                .render()
                .context("Failed to compute the standalone content")?,
        )
        .context("Writing the standalone file")?;

        // Execute agent-specific logic
        agent.execute(&standalone_path)
    }
}
