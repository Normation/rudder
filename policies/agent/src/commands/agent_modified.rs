// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use crate::{AgentState, Output, OutputArgs};
use clap::Args;
use regex::Regex;
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Args, Debug)]
pub struct ModifiedArgs {
    #[command(flatten)]
    pub output: OutputArgs,
}

pub fn run(state: &AgentState, options: &ModifiedArgs) -> anyhow::Result<ExitCode> {
    let out = Output::new(options.output);

    let dated = Regex::new(r"^(_.*)_[0-9]+_[^_]*_[^_]*_.._.._.._.._...._cf[A-Za-z0-9_]+$").unwrap();
    let suffix = Regex::new(r"_cf[A-Za-z0-9_]+$").unwrap();

    let mut names = BTreeSet::new();
    for entry in fs::read_dir(&state.paths.agent_modifed_files)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let name = dated.replace(&name, "$1");
        names.insert(suffix.replace(&name, "").into_owned());
    }

    for name in &names {
        let mut found = Vec::new();
        if let Some(rest) = name.strip_prefix('_') {
            search(Path::new("/"), rest, &mut found);
        }
        if found.is_empty() {
            out.msg(&format!("{}", name.replacen('_', "/", 1).replace('_', "?")));
        }
        for path in &found {
            out.msg(&format!("{}", path.display()));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn canonify(name: &OsStr) -> String {
    name.as_bytes()
        .iter()
        .map(|&b| {
            if b.is_ascii_alphanumeric() {
                b as char
            } else {
                '_'
            }
        })
        .collect()
}

fn search(dir: &Path, rest: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let name = canonify(&entry.file_name());
        let Some(tail) = rest.strip_prefix(name.as_str()) else {
            continue;
        };

        if tail.is_empty() {
            if path.exists() {
                found.push(path);
            }
        } else if let Some(next) = tail.strip_prefix('_') {
            if path.is_dir() {
                search(&path, next, found);
            }
        }
    }
}
