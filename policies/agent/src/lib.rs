// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use anyhow::Result;
use clap::{Parser, Subcommand};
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
}

#[derive(Subcommand, Debug)]
pub enum AgentAction {
    /// Disable the agent
    Disable(agent_disable::DisableArgs),

    /// Enable the agent
    Enable(agent_enable::EnableArgs),

    /// Display a summary of agent information
    Info(agent_info::InfoArgs),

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
            AgentAction::Modified(x) => agent_modified::run(&state, &x),
            AgentAction::Restore(x) => agent_restore::run(&state, &x),
        },
    }
}
