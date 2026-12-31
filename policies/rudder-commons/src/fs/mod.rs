// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Choose how to open a file before choosing how to interpret its bytes.
//!
//! * [`read_text_file`] and [`read_if_exists`] use CFEngine-compatible path
//!   resolution on Linux and standard filesystem resolution elsewhere.
//! * On Linux, use `safefs::SafeOpenOptions` to select a stricter policy, then pass
//!   the opened file to [`read_text`]. Reading that handle avoids resolving a path
//!   a second time after it has been checked.
//! * For a managed destination that may be absent, use [`read_if_exists`]. If a
//!   backup must preserve the original bytes, call [`crate::text_encoding::decode`]
//!   on that buffer for comparison and write the buffer itself to the backup.

mod atomic;
pub mod safefs;
pub use atomic::{atomic_write, atomic_write_private, atomic_write_strict};

use crate::text_encoding;
use anyhow::{Context, Result};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Read from the current position through EOF and decode UTF-8 (with or without
/// a BOM) or UTF-16LE with a BOM. The caller controls how the reader was opened.
///
/// ```no_run
/// # #[cfg(target_os = "linux")]
/// # fn example(path: &std::path::Path) -> anyhow::Result<String> {
/// use rudder_commons::fs::{read_text, safefs::{SafeOpenOptions, TrustPolicy}};
///
/// let file = SafeOpenOptions::new(TrustPolicy::Strict).open(path)?;
/// read_text(file)
/// # }
/// ```
pub fn read_text(mut reader: impl Read) -> Result<String> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(text_encoding::decode(&bytes)?.into_owned())
}

#[cfg(target_os = "linux")]
fn open_for_read(path: &Path) -> Result<File, safefs::SafeFsError> {
    safefs::SafeOpenOptions::new(safefs::TrustPolicy::CfengineCompatible).open(path)
}

/// Open using CFEngine trust checks on Linux and [`File::open`] elsewhere,
/// then decode the opened file with [`read_text`].
pub fn read_text_file(path: &Path) -> Result<String> {
    #[cfg(target_os = "linux")]
    let file = open_for_read(path);
    #[cfg(not(target_os = "linux"))]
    let file = File::open(path);
    let file = file.with_context(|| format!("Failed to open {}", path.display()))?;
    read_text(file).with_context(|| format!("Failed to read text from {}", path.display()))
}

#[cfg(target_os = "linux")]
/// Read the file as bytes if it exists. On Linux, resolve the path using CFEngine trust checks.
pub fn read_if_exists(path: &Path) -> Result<Option<Vec<u8>>> {
    use self::safefs::SafeFsError;
    use std::io::ErrorKind;

    let mut file = match open_for_read(path) {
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
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Failed to read file {}", path.display())),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn read_text_file_rejects_procfs_symlinks() {
        let err = read_text_file(Path::new("/proc/self/status")).unwrap_err();
        assert!(matches!(
            err.downcast_ref(),
            Some(safefs::SafeFsError::ProcfsSymlink(_))
        ));
    }
}
