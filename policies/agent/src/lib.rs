// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use anyhow::Result;
use clap::{Args, Parser, Subcommand};
use std::ffi::OsString;
use std::iter;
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
    SetForceAudit(legacy::LegacyArgs),

    /// Start the agent
    #[command(disable_help_flag = true)]
    Start(legacy::LegacyArgs),

    /// Stop the agent
    #[command(disable_help_flag = true)]
    Stop(legacy::LegacyArgs),

    /// Show the agent status
    #[command(disable_help_flag = true)]
    Status(legacy::LegacyArgs),

    /// Allow agent to run in enforce mode (default)
    #[command(name = "unset-force-audit", disable_help_flag = true)]
    UnsetForceAudit(legacy::LegacyArgs),

    /// Update policies on agent
    #[command(disable_help_flag = true)]
    Update(legacy::LegacyArgs),

    /// Get the agent version
    #[command(disable_help_flag = true)]
    Version(legacy::LegacyArgs),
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
            let out = Output::new(x.output);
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
            AgentAction::Check(args) => {
                let args = ["agent", "check"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Diff(args) => {
                let args = ["agent", "diff"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::FactoryReset(args) => {
                let args = ["agent", "factory-reset"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Health(args) => {
                let args = ["agent", "health"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::History(args) => {
                let args = ["agent", "history"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Inventory(args) => {
                let args = ["agent", "inventory"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Log(args) => {
                let args = ["agent", "log"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Modified(args) => {
                let args = ["agent", "modified"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::PolicyServer(args) => {
                let args = ["agent", "policy-server"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Reset(args) => {
                let args = ["agent", "reset"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Restore(args) => {
                let args = ["agent", "restore"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Run(args) => {
                let args = ["agent", "run"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::ServerKeysReset(args) => {
                let args = ["agent", "server-key-reset"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::SetForceAudit(args) => {
                let args = ["agent", "set-force-audit"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Start(args) => {
                let args = ["agent", "start"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Stop(args) => {
                let args = ["agent", "stop"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Status(args) => {
                let args = ["agent", "status"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::UnsetForceAudit(args) => {
                let args = ["agent", "unset-force-audit"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Update(args) => {
                let args = ["agent", "update"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
            AgentAction::Version(args) => {
                let args = ["agent", "version"]
                    .into_iter()
                    .map(OsString::from)
                    .chain(args.args)
                    .collect();
                legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
            }
        },
        Commands::Legacy(args) => {
            legacy::run(&state.paths.legacy_cli, &legacy::LegacyArgs { args })
        }
    }
}
