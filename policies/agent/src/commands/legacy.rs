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

pub fn run(legacy_cli: &Path, args: &LegacyArgs) -> Result<ExitCode> {
    use std::os::unix::process::CommandExt;
    println!("{:?}", args.args);
    let err = Command::new(legacy_cli).args(&args.args).exec();
    Err(err).with_context(|| format!("Could not run the legacy CLI '{}'", legacy_cli.display()))
}
