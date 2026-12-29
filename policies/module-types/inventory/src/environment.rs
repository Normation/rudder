// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The `ENVS` section: the environment variables of the system, which are the ones systemd gives to
//! every service it starts.
//!
//! We never report our own environment: it can come from the shell of an administrator, with
//! secrets in it, and [`crate::util::clean_environment`] drops it anyway.

use std::path::Path;

use serde::Serialize;
use tracing::{debug, instrument, warn};

use crate::util::cmd;

/// Only exists when systemd is the running init, this is what `sd_booted(3)` checks.
const SYSTEMD_BOOTED_PATH: &str = "/run/systemd/system";

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub struct EnvironmentVariable {
    key: String,
    #[serde(rename = "VAL")]
    value: String,
}

/// Without systemd there is no system-wide environment to read, and nothing is reported.
#[instrument(level = "debug", name = "environment")]
pub fn inventory() -> Vec<EnvironmentVariable> {
    if !Path::new(SYSTEMD_BOOTED_PATH).is_dir() {
        debug!("Not running systemd, reporting no environment variable");
        return vec![];
    }
    let variables = match cmd("systemctl", &["show-environment"]) {
        Ok(output) => parse(&output),
        Err(e) => {
            warn!("Could not read the environment of the system, reporting none: {e:#}");
            vec![]
        }
    };
    debug!("Found {} environment variables", variables.len());
    variables
}

/// Parses `KEY=value` lines.
///
/// There is also a JSON output, but not in all the versions of systemd we support.
fn parse(output: &str) -> Vec<EnvironmentVariable> {
    output
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| EnvironmentVariable {
            key: key.to_string(),
            // The server refuses the whole inventory for a control character XML does not allow.
            value: unquote(value).replace(
                |c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t'),
                "",
            ),
        })
        .collect()
}

/// Decodes a value written as `$'value'`, which systemd does when it contains white space or
/// characters that are special in a shell. Older versions never do it.
fn unquote(value: &str) -> String {
    let Some(quoted) = value.strip_prefix("$'").and_then(|v| v.strip_suffix('\'')) else {
        return value.to_string();
    };

    let mut decoded = String::with_capacity(quoted.len());
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            decoded.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => decoded.push('\n'),
            Some('r') => decoded.push('\r'),
            Some('t') => decoded.push('\t'),
            // The other control characters, which we do not report: `\a`, `\b`, `\f`, `\v`, or
            // three octal digits.
            Some('a' | 'b' | 'f' | 'v') => (),
            Some('0'..='7') => {
                chars.nth(1);
            }
            // An escaped quote or backslash.
            Some(c) => decoded.push(c),
            None => (),
        }
    }
    decoded
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn variable(key: &str, value: &str) -> EnvironmentVariable {
        EnvironmentVariable {
            key: key.to_string(),
            value: value.to_string(),
        }
    }

    #[test]
    fn it_parses_the_environment_of_systemd() {
        let output = r"LANG=en_US.UTF-8
PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin
EMPTY=
OPTS=-Dkey=value
SPACES=$'two words'
QUOTES=$'it\'s a \\ and a $HOME'
LINES=$'one\ntwo\tthree'
ACCENTS=$'é è'
CONTROL=$'\033[1mbold\a'";
        assert_eq!(
            parse(output),
            vec![
                variable("LANG", "en_US.UTF-8"),
                variable("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin"),
                variable("EMPTY", ""),
                variable("OPTS", "-Dkey=value"),
                variable("SPACES", "two words"),
                variable("QUOTES", r"it's a \ and a $HOME"),
                variable("LINES", "one\ntwo\tthree"),
                variable("ACCENTS", "é è"),
                variable("CONTROL", "[1mbold"),
            ]
        );
    }

    #[test]
    fn it_parses_an_empty_environment() {
        assert_eq!(parse(""), vec![]);
    }

    /// Older versions of systemd do not quote anything.
    #[test]
    fn it_parses_unquoted_values() {
        assert_eq!(
            parse("A=two words\\n\nB=\x1b[1mbold"),
            vec![variable("A", r"two words\n"), variable("B", "[1mbold")]
        );
    }
}
