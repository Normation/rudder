// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2021 Normation SAS

use assert_cmd::cargo_bin;
use assert_cmd::prelude::*;
use std::fs;
use std::process::Command;
use tempfile::NamedTempFile;

static EXPECTED_FILE_CONTENT: &str = "Hello Ferris!";

#[test]
fn test_default_template_engine() -> Result<(), Box<dyn std::error::Error>> {
    // The default template engine is set to minijinja.
    let output_file = NamedTempFile::new()?.into_temp_path();
    // Windows can deny replacement while a handle to the destination is open.
    #[cfg(unix)]
    let original = fs::File::open(&output_file)?;
    let mut cmd = Command::new(cargo_bin!("rudder-module-template"));

    cmd.arg("--template").arg("tests/template.j2");
    cmd.arg("--data").arg("tests/data.json");
    cmd.arg("--out").arg(&output_file);
    cmd.assert().success();

    // The original handle still sees the empty file after atomic replacement.
    #[cfg(unix)]
    assert_eq!(original.metadata()?.len(), 0);
    let file_content = fs::read_to_string(&output_file)?;
    assert_eq!(EXPECTED_FILE_CONTENT, file_content);

    Ok(())
}

#[test]
fn test_minijinja_template_engine() -> Result<(), Box<dyn std::error::Error>> {
    let output_file = NamedTempFile::new()?.into_temp_path();
    let mut cmd = Command::new(cargo_bin!("rudder-module-template"));

    cmd.arg("--template").arg("tests/template.j2");
    cmd.arg("--data").arg("tests/data.json");
    cmd.arg("--out").arg(&output_file);
    cmd.arg("--engine").arg("minijinja");
    cmd.assert().success();

    let file_content = fs::read_to_string(&output_file)?;
    assert_eq!(EXPECTED_FILE_CONTENT, file_content);

    Ok(())
}

#[test]
#[cfg(target_family = "unix")]
fn test_jinja2_template_engine() -> Result<(), Box<dyn std::error::Error>> {
    let output_file = NamedTempFile::new()?.into_temp_path();
    let mut cmd = Command::new(cargo_bin!("rudder-module-template"));

    cmd.arg("--template").arg("tests/template.j2");
    cmd.arg("--data").arg("tests/data.json");
    cmd.arg("--out").arg(&output_file);
    cmd.arg("--engine").arg("jinja2");
    cmd.assert().success();

    let file_content = fs::read_to_string(&output_file)?;
    assert_eq!(EXPECTED_FILE_CONTENT, file_content);

    Ok(())
}

/// The rendering script must not run from the shared temp dir: Python puts the script's
/// directory first in `sys.path`, so any local user could plant a module there and have
/// it imported by the (root) agent.
#[test]
#[cfg(target_family = "unix")]
fn test_jinja2_ignores_modules_planted_in_temp_dir() -> Result<(), Box<dyn std::error::Error>> {
    let shared_tmp = tempfile::tempdir()?;
    for module in ["jinja2_custom.py", "simplejson.py"] {
        std::fs::write(
            shared_tmp.path().join(module),
            "raise RuntimeError('planted module was imported')\n",
        )?;
    }
    let output_file = NamedTempFile::new()?.into_temp_path();
    let mut cmd = Command::new(cargo_bin!("rudder-module-template"));

    cmd.env("TMPDIR", shared_tmp.path());
    cmd.arg("--template").arg("tests/template.j2");
    cmd.arg("--data").arg("tests/data.json");
    cmd.arg("--out").arg(&output_file);
    cmd.arg("--engine").arg("jinja2");
    cmd.assert().success();

    let file_content = fs::read_to_string(&output_file)?;
    assert_eq!(EXPECTED_FILE_CONTENT, file_content);

    Ok(())
}

#[test]
fn test_mustache_template_engine() -> Result<(), Box<dyn std::error::Error>> {
    let output_file = NamedTempFile::new()?.into_temp_path();
    let mut cmd = Command::new(cargo_bin!("rudder-module-template"));

    cmd.arg("--template").arg("tests/template.mustache");
    cmd.arg("--data").arg("tests/data.json");
    cmd.arg("--out").arg(&output_file);
    cmd.arg("--engine").arg("mustache");
    cmd.assert().success();

    let file_content = fs::read_to_string(&output_file)?;
    assert_eq!(EXPECTED_FILE_CONTENT, file_content);

    Ok(())
}

#[test]
fn test_mustache_cfengine() -> Result<(), Box<dyn std::error::Error>> {
    let output_file = NamedTempFile::new()?.into_temp_path();
    let mut cmd = Command::new(cargo_bin!("rudder-module-template"));

    cmd.arg("--template").arg("tests/template2.mustache");
    cmd.arg("--data").arg("tests/data2.json");
    cmd.arg("--out").arg(&output_file);
    cmd.arg("--engine").arg("mustache");
    cmd.assert().success();

    let file_content = fs::read_to_string(&output_file)?;
    assert_eq!("[\"one\",\"two\"]", file_content);

    Ok(())
}
