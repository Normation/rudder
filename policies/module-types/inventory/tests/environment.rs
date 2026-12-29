// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! This changes the environment of the whole process, so it has to stay the only test of this file:
//! each file in `tests/` is a process of its own, and the tests in a file run in parallel.

use std::{collections::BTreeMap, env, ffi::OsStr, os::unix::ffi::OsStrExt, process::Command};

use rudder_module_inventory::util::clean_environment;

/// Neither what we report nor what we run may see the variables of the shell we are started from.
#[test]
fn it_drops_the_environment_of_the_caller() {
    // SAFETY: This is the only test of the process.
    unsafe {
        env::set_var("VAULT_TOKEN", "secret");
        // Takes precedence over `LANG`.
        env::set_var("LC_ALL", "fr_FR.UTF-8");
        env::set_var("PATH", "/home/user/bin");
        // `env::vars` panics on a variable that is not UTF-8.
        env::set_var("NOT_UTF8", OsStr::from_bytes(b"\xff"));
        clean_environment().unwrap();
    }

    let expected = BTreeMap::from([
        ("LANG".to_string(), "C".to_string()),
        (
            "PATH".to_string(),
            "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".to_string(),
        ),
    ]);
    assert_eq!(env::vars().collect::<BTreeMap<_, _>>(), expected);

    let output = Command::new("env").output().unwrap();
    let inherited: BTreeMap<String, String> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|l| l.split_once('=').unwrap())
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(inherited, expected);
}
