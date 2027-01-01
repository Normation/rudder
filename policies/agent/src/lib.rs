// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use anyhow::Result;
use clap::{Parser, Subcommand};
use std::ffi::OsString;
use std::process::ExitCode;

pub mod backends;
pub use backends::*;
mod agent_state;
pub use agent_state::*;
mod config;
pub use config::*;

mod paths;
pub use paths::Paths;

mod service;

mod commands;
pub use commands::*;

mod output;
pub use output::*;

/// Rudder agent command line interface
#[derive(Parser, Debug)]
#[command(name = "rudder")]
#[command(about = "Rudder generic command line interface", long_about = None)]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
    #[arg(long, action = clap::ArgAction::Count, global = true)]
    pub verbose: u8,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Rudder agent related commands
    Agent {
        #[command(subcommand)]
        action: AgentAction,
    },
    /// Rudder client
    Client(commands::rudder_client::RudderClientArgs),
    #[command(external_subcommand)]
    Legacy(Vec<OsString>),
}

#[derive(Subcommand, Debug)]
pub enum AgentAction {
    /// Check if rudder agent has no problem and is running properly
    #[command(disable_help_flag = true)]
    Check(legacy::LegacyArgs),

    /// Show diff between current file and the one before agent modification
    #[command(disable_help_flag = true)]
    Diff(legacy::LegacyArgs),

    /// Disable the agent
    Disable(agent_disable::DisableArgs),

    /// Enable the agent
    Enable(agent_enable::EnableArgs),

    /// Re-initialise the agent to make it be seen as a new node on the server
    #[command(name = "factory-reset", disable_help_flag = true)]
    FactoryReset(legacy::LegacyArgs),

    /// Monitor agent health
    #[command(disable_help_flag = true)]
    Health(legacy::LegacyArgs),

    /// Read log of old agent runs
    #[command(disable_help_flag = true)]
    History(legacy::LegacyArgs),

    /// Display a summary of agent information
    Info(agent_info::InfoArgs),

    /// Force the agent to create and send a new inventory
    #[command(disable_help_flag = true)]
    Inventory(legacy::LegacyArgs),

    /// Read log of old agent runs
    #[command(disable_help_flag = true)]
    Log(legacy::LegacyArgs),

    /// List modified files
    #[command(disable_help_flag = true)]
    Modified(legacy::LegacyArgs),

    /// displays or set the policy server
    #[command(name = "policy-server", disable_help_flag = true)]
    PolicyServer(legacy::LegacyArgs),

    /// Reset agent status and cache
    #[command(disable_help_flag = true)]
    Reset(legacy::LegacyArgs),

    /// Restore a file as it was before Rudder modification
    #[command(disable_help_flag = true)]
    Restore(legacy::LegacyArgs),

    /// Force run agent policies
    #[command(disable_help_flag = true)]
    Run(legacy::LegacyArgs),

    /// Reset all keys known from this node
    #[command(name = "server-keys-reset", disable_help_flag = true)]
    ServerKeysReset(legacy::LegacyArgs),

    /// Force rudder-agent to run in audit mode
    #[command(name = "set-force-audit", disable_help_flag = true)]
    SetForceAudit(OutputArgs),

    /// Start the agent
    #[command(disable_help_flag = true)]
    Start(OutputArgs),

    /// Stop the agent
    #[command(disable_help_flag = true)]
    Stop(agent_stop::StopArgs),

    /// Show the agent services statuses
    #[command(disable_help_flag = true, hide = true)]
    Status(OutputArgs),

    /// Allow agent to run in enforce mode (default)
    #[command(name = "unset-force-audit", disable_help_flag = true)]
    UnsetForceAudit(OutputArgs),

    /// Update policies on agent
    #[command(disable_help_flag = true)]
    Update(legacy::LegacyArgs),

    /// Get the agent version
    #[command(disable_help_flag = true)]
    Version(OutputArgs),

    /// List modified files
    Modified(agent_modified::ModifiedArgs),

    /// Restore a file as it was before Rudder modification
    Restore(agent_restore::RestoreArgs),
}

// List of actions that require the agent to be enabled
pub fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    rudder_cli::logs::init(
        cli.verbose,
        false,
        rudder_cli::logs::OutputFormat::Human,
        None,
    )?;
    let state = if std::env::consts::OS == "windows" {
        AgentState::windows()
    } else {
        AgentState::unix()
    };

    match cli.command {
        Commands::Client(x) => {
            let out = Output::new(&x.output);
            let spinner = out.spinner("Waiting for policy server response...");
            match rudder_client::call_curl(&state, &x) {
                Ok(r) => {
                    if let Some(s) = spinner {
                        s.stop_with_symbol("✓");
                    }
                    out.msg(&serde_json::to_string_pretty(&r)?);
                    Ok(ExitCode::SUCCESS)
                }
                Err(e) => {
                    if let Some(s) = spinner {
                        s.stop_with_symbol("❌");
                    }
                    out.error(&format!("{}", e));
                    Ok(ExitCode::FAILURE)
                }
            }
        }
        Commands::Agent { action } => match action {
            AgentAction::Disable(x) => agent_disable::run(&state, &x),
            AgentAction::Enable(x) => agent_enable::run(&state, &x),
            AgentAction::Info(x) => agent_info::run(&state, &x),
            AgentAction::Check(args) => legacy::run_agent(&state.paths.legacy_cli, "check", args),
            AgentAction::Diff(args) => legacy::run_agent(&state.paths.legacy_cli, "diff", args),
            AgentAction::FactoryReset(args) => {
                legacy::run_agent(&state.paths.legacy_cli, "factory-reset", args)
            }
            AgentAction::Health(args) => legacy::run_agent(&state.paths.legacy_cli, "health", args),
            AgentAction::History(args) => {
                legacy::run_agent(&state.paths.legacy_cli, "history", args)
            }
            AgentAction::Inventory(args) => {
                legacy::run_agent(&state.paths.legacy_cli, "inventory", args)
            }
            AgentAction::Log(args) => legacy::run_agent(&state.paths.legacy_cli, "log", args),
            AgentAction::Modified(args) => {
                legacy::run_agent(&state.paths.legacy_cli, "modified", args)
            }
            AgentAction::PolicyServer(args) => {
                legacy::run_agent(&state.paths.legacy_cli, "policy-server", args)
            }
            AgentAction::Reset(args) => legacy::run_agent(&state.paths.legacy_cli, "reset", args),
            AgentAction::Restore(args) => {
                legacy::run_agent(&state.paths.legacy_cli, "restore", args)
            }
            AgentAction::Run(args) => legacy::run_agent(&state.paths.legacy_cli, "run", args),
            AgentAction::ServerKeysReset(args) => {
                legacy::run_agent(&state.paths.legacy_cli, "server-keys-reset", args)
            }
            AgentAction::SetForceAudit(args) => agent_set_force_audit::run(&state, &args),
            AgentAction::Start(args) => agent_start::run(&state, &args),
            AgentAction::Stop(args) => agent_stop::run(&state, &args),
            AgentAction::Status(args) => agent_status::run(&state, &args),
            AgentAction::UnsetForceAudit(args) => agent_unset_force_audit::run(&state, &args),
            AgentAction::Update(args) => legacy::run_agent(&state.paths.legacy_cli, "update", args),
            AgentAction::Version(args) => agent_version::run(&state, &args),
            AgentAction::Modified(x) => agent_modified::run(&state, &x),
            AgentAction::Restore(x) => agent_restore::run(&state, &x),
        },
        Commands::Legacy(args) => legacy::run(&state.paths.legacy_cli, &args),
    }
}
