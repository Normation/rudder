use anyhow::{Context, Result};
use clap::Args;
use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitCode};

#[derive(Args, Debug)]
pub struct LegacyArgs {
    #[arg(
        num_args = 0..,
        trailing_var_arg = true,
        allow_hyphen_values = true,
    )]
    pub args: Vec<OsString>,
}

pub fn run(legacy_cli: &Path, args: &[OsString]) -> Result<ExitCode> {
    use std::os::unix::process::CommandExt;
    let err = Command::new(legacy_cli).args(args).exec();
    Err(err).with_context(|| format!("Could not run the legacy CLI '{}'", legacy_cli.display()))
}

/// Run `rudder agent <action>`
pub fn run_agent(legacy_cli: &Path, action: &str, args: LegacyArgs) -> Result<ExitCode> {
    let args: Vec<OsString> = ["agent", action]
        .into_iter()
        .map(OsString::from)
        .chain(args.args)
        .collect();
    run(legacy_cli, &args)
}
