use clap::Args;
use colored::Colorize;
use std::io::{self, IsTerminal};

#[derive(Args, Debug, Clone, Copy)]
pub struct OutputArgs {
    /// Quiet mode (display only error message)
    #[arg(short = 'q')]
    pub quiet: bool,

    /// No color output
    #[arg(short = 'c')]
    pub no_color: bool,
}

pub struct Output {
    quiet: bool,
    color: bool,
}

impl Output {
    pub fn new(args: OutputArgs) -> Self {
        Self {
            quiet: args.quiet,
            color: !args.no_color && io::stdout().is_terminal(),
        }
    }

    pub fn ok(&self, msg: &str) {
        if !self.quiet && self.color {
            println!("{}: {msg}", "ok".green().bold());
        } else if !self.quiet {
            println!("{}: {msg}", "ok".bold());
        }
    }
    pub fn error(&self, msg: &str) {
        if !self.quiet && self.color {
            println!("{}: {msg}", "error".red().bold());
        } else if !self.quiet {
            println!("{}: {msg}", "error".bold());
        }
    }
}
