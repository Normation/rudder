// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Choose how to open a file before choosing how to interpret its bytes.
//!
//! * [`open`], [`open_if_exists`], [`read_text_file`] and [`read_if_exists`] use
//!   CFEngine-compatible path resolution on Linux and standard resolution elsewhere.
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

#[cfg(not(target_os = "linux"))]
fn open_for_read(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

/// Open for reading with CFEngine trust checks on Linux and [`File::open`] elsewhere.
/// Use the returned handle for streaming, metadata checks, or bounded reads.
pub fn open(path: &Path) -> Result<File> {
    open_for_read(path).with_context(|| format!("Failed to open {}", path.display()))
}

/// Like [`open`], returning `None` only when opening the path reports `NotFound`.
pub fn open_if_exists(path: &Path) -> Result<Option<File>> {
    use std::io::ErrorKind;

    match open_for_read(path) {
        Ok(file) => Ok(Some(file)),
        #[cfg(target_os = "linux")]
        Err(safefs::SafeFsError::Io { error, .. }) if error.kind() == ErrorKind::NotFound => {
            Ok(None)
        }
        #[cfg(not(target_os = "linux"))]
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        // Module reports show only the outer message. Keep the refusal reason visible.
        Err(error) => {
            let message = format!("Failed to read file {}: {error}", path.display());
            Err(error).context(message)
        }
    }
}

/// Open with [`open`] and decode the opened file with [`read_text`].
pub fn read_text_file(path: &Path) -> Result<String> {
    read_text(open(path)?).with_context(|| format!("Failed to read text from {}", path.display()))
}

/// Read the original bytes using [`open_if_exists`].
pub fn read_if_exists(path: &Path) -> Result<Option<Vec<u8>>> {
    let Some(mut file) = open_if_exists(path)? else {
        return Ok(None);
    };
    let mut content = Vec::new();
    file.read_to_end(&mut content)
        .with_context(|| format!("Failed to read file {}", path.display()))?;
    Ok(Some(content))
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
