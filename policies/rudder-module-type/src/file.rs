// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use anyhow::{Context, Result};
use std::path::Path;

#[cfg(target_os = "linux")]
/// Read the file as bytes if it exists. On Linux, resolve the path using CFEngine trust checks.
pub fn read_if_exists(path: &Path) -> Result<Option<Vec<u8>>> {
    use crate::safefs::{SafeFsError, SafeOpenOptions, TrustPolicy};
    use std::io::{ErrorKind, Read};

    let mut file = match SafeOpenOptions::new(TrustPolicy::CfengineCompatible)
        .read(true)
        .open(path)
    {
        Ok(file) => file,
        Err(SafeFsError::Io { error, .. }) if error.kind() == ErrorKind::NotFound => {
            return Ok(None);
        }
        // Only the outer message is reported, and the cause does not contain any content
        Err(e) => anyhow::bail!("Failed to read file {}: {e}", path.display()),
    };
    let mut content = Vec::new();
    file.read_to_end(&mut content)
        .with_context(|| format!("Failed to read file {}", path.display()))?;
    Ok(Some(content))
}

#[cfg(not(target_os = "linux"))]
/// Read the file as bytes if it exists. On Linux, resolve the path using CFEngine trust checks.
pub fn read_if_exists(path: &Path) -> Result<Option<Vec<u8>>> {
    if !path.exists() {
        return Ok(None);
    }
    std::fs::read(path)
        .map(Some)
        .with_context(|| format!("Failed to read file {}", path.display()))
}
