// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
#![cfg(target_os = "linux")]

use rstest::rstest;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

/// Runs the CLI with a fake `systemctl`, returns its exit code and the `systemctl` calls
fn run(action: &str, systemctl_code: i32) -> (Option<i32>, String) {
    let dir = tempfile::tempdir().unwrap();
    let calls = dir.path().join("calls");
    let systemctl = dir.path().join("systemctl");
    fs::write(
        &systemctl,
        format!("#!/bin/sh\necho \"$@\" >> \"$CALLS\"\nexit {systemctl_code}\n"),
    )
    .unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_agent"))
        .args(["agent", action])
        .env("PATH", dir.path())
        .env("CALLS", &calls)
        .status()
        .unwrap();
    (status.code(), fs::read_to_string(&calls).unwrap())
}

#[rstest]
#[case::start("start", "start -- rudder-agent\n")]
#[case::stop("stop", "stop -- rudder-agent\n")]
fn acts_on_the_agent_service(#[case] action: &str, #[case] expected: &str) {
    assert_eq!(run(action, 0), (Some(0), expected.to_string()));
}

#[rstest]
#[case::failure("start", 5, 1)]
#[case::inactive_service("status", 3, 3)]
fn reports_failures_in_the_exit_code(
    #[case] action: &str,
    #[case] systemctl_code: i32,
    #[case] expected: i32,
) {
    assert_eq!(run(action, systemctl_code).0, Some(expected));
}
