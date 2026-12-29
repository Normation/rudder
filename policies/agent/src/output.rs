use clap::Args;
use colored::Colorize;
use rudder_cli::spinner::Animation;
use std::io::{self, IsTerminal};

#[derive(Args, Debug, Clone, Copy)]
pub struct OutputArgs {
    /// Quiet mode (display only error message)
    #[arg(short = 'q')]
    pub quiet: bool,

    /// No color output
    #[arg(long)]
    pub no_color: bool,
}

pub struct Output {
    quiet: bool,
    color: bool,
}

impl Output {
    pub fn new(args: &OutputArgs) -> Self {
        Self {
            quiet: args.quiet,
            color: !args.no_color && io::stdout().is_terminal(),
        }
    }

    pub fn spinner(&self, msg: &str) -> Option<Animation> {
        if self.color {
            Some(Animation::start(msg.to_string()))
        } else {
            None
        }
    }

    pub fn msg(&self, msg: &str) {
        if !self.quiet {
            println!("{}", msg);
        }
    }

    pub fn forced_msg(&self, msg: &str) {
        println!("{}", msg);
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
