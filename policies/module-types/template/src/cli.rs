// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2021 Normation SAS

use crate::engine::Mode;
use crate::{Engine, compute_diff_or_warning};

use anyhow::{Context, Result, bail};
use clap::Parser;
use rudder_commons::{fs, text_encoding};
use serde_json::Value;
use std::io;
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about, long_about = None)]
pub struct Cli {
    /// Template engine
    #[arg(short, long, default_value_t = Engine::Minijinja)]
    engine: Engine,

    /// Template file
    #[arg(short, long)]
    template: PathBuf,

    /// JSON data file
    #[arg(short, long)]
    data: PathBuf,

    /// Output file
    #[arg(short, long)]
    out: PathBuf,

    /// Audit mode
    #[arg(short, long)]
    audit: bool,

    /// Controls output of diffs
    #[arg(short, long)]
    show_content: bool,

    /// Trust level for the template content
    #[arg(long, default_value_t = Mode::Sandboxed)]
    mode: Mode,
}

impl Cli {
    pub fn run() -> Result<()> {
        let cli = Cli::parse();
        let data = io::read_to_string(fs::open(&cli.data)?)
            .with_context(|| format!("Failed to load data {}", cli.data.display()))?;
        if data.is_empty() {
            bail!("The data file '{}' is empty.", cli.data.display());
        }

        let value: Value = serde_json::from_str(&data)?;
        let renderer = cli.engine.renderer(None)?;
        let output = renderer.render(Some(cli.template.as_path()), None, &value, cli.mode)?;

        let bytes = fs::read_if_exists(&cli.out)?;
        let content = bytes
            .as_deref()
            .map(text_encoding::decode)
            .transpose()
            .with_context(|| format!("Failed to decode {}", cli.out.display()))?;
        let already_correct = content.as_deref() == Some(output.as_str());

        let reported_diff = compute_diff_or_warning(
            content.as_deref().unwrap_or_default(),
            &output,
            cli.out.to_string_lossy().as_ref(),
            cli.show_content,
        );

        match (already_correct, content.is_some(), cli.audit) {
            (true, _, _) => {
                println!("Output file '{}' already correct", cli.out.display());
                return Ok(());
            }
            (false, true, true) => {
                bail!(
                    "Output file '{}' is present but content is not up to date.\ndiff:\n{reported_diff}",
                    cli.out.display()
                )
            }
            (false, false, true) => {
                bail!("Output file '{}' does not exist", cli.out.display());
            }
            (false, ap, false) => {
                fs::atomic_write(&cli.out, output.as_bytes())
                    .with_context(|| format!("Failed to write file '{}'", cli.out.display()))?;

                let action = if ap { "Replaced" } else { "Written new" };

                println!(
                    "{action} '{}' content from template '{}'",
                    cli.out.display(),
                    cli.template.display()
                );
                if cli.show_content {
                    println!("\ndiff:\n{reported_diff}")
                }
            }
        }
        Ok(())
    }
}
