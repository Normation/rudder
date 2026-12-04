// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2025 Normation SAS
use anyhow::{Result, bail};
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
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Rudder agent related commands
    Agent {
        #[command(subcommand)]
        action: AgentAction,
    },
}

#[derive(Subcommand, Debug)]
pub enum AgentAction {
    /// Disable the agent
    Disable(agent_disable::DisableArgs),

    /// Enable the agent
    Enable(agent_enable::EnableArgs),
}

// List of actions that require the agent to be enabled
pub fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let state = if std::env::consts::OS == "windows" {
        AgentState::windows()
    } else {
        AgentState::unix()
    };

    match cli.command {
        Commands::Agent { action } => match action {
            AgentAction::Disable(x) => agent_disable::run(&state, &x),
            AgentAction::Enable(x) => agent_enable::run(&state, &x),
            _ => bail!("not implemented yet"),
        },
    }
}
