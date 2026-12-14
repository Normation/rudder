// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Reading and writing key, certificate and settings files: bounded, zeroized, with
//! permissions checked on the opened file and set when a file is created.
//!
//! What "permissions" means is platform-specific (`unix`: owner and mode, `windows`:
//! owner and DACL); the rules are the same, see DESIGN.md.

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as sys;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as sys;

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Result, anyhow, bail};
use zeroize::Zeroizing;

/// Key and certificate files are a few KiB (a 16384-bit RSA private key is about 13 KiB
/// in PEM).
pub(crate) const MAX_FILE_SIZE: usize = 64 * 1024;

/// Whether a file holds a secret, which decides who else may read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Visibility {
    Public,
    Private,
}

/// A file's content, and the permissions of the file handle it was read from: the
/// check applies to these bytes even if the path is changed in between.
pub(crate) struct ReadFile {
    content: Zeroizing<Vec<u8>>,
    access: sys::FileAccess,
}

impl ReadFile {
    /// Opens without following a symlink in the last component, and requires a regular
    /// file. The parent directories must be trusted, see DESIGN.md.
    pub(crate) fn read(path: &Path) -> Result<Self> {
        Self::read_up_to(path, MAX_FILE_SIZE)
    }

    /// [`ReadFile::read`], for a file that may be larger than a key.
    pub(crate) fn read_up_to(path: &Path, max_size: usize) -> Result<Self> {
        let (mut file, access) = sys::open_read(path)?;
        let content = read_bounded(&mut file, max_size)?;
        Ok(Self { content, access })
    }

    pub(crate) fn content(&self) -> &[u8] {
        &self.content
    }

    /// Only trusted accounts may own or modify the file, or access it at all when it
    /// holds a secret: `root` and the current user on Unix, SYSTEM, Administrators and
    /// the current user on Windows.
    pub(crate) fn check_access(&self, visibility: Visibility) -> Result<()> {
        self.access.check(visibility)
    }
}

/// Creates a file that must not exist yet, with the permissions its visibility allows.
///
/// Never replaces a file: the caller decides what happens to an existing one (`agent
/// check` moves the old certificate to a backup first). The exclusive creation also
/// refuses a symlink at the path, so nothing is written through one.
pub(crate) fn create(path: &Path, content: &[u8], visibility: Visibility) -> Result<()> {
    let mut file = sys::create_new(path, visibility)?;
    let written = file.write_all(content).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        // A partial file would block the next creation.
        return Err(with_cleanup(e.into(), path));
    }
    Ok(())
}

/// Replaces a file, or creates it, atomically: the content goes to a new file next to
/// it, with the permissions its visibility allows, which is then renamed over it. The
/// old file's permissions are not kept.
pub(crate) fn replace(path: &Path, content: &[u8], visibility: Visibility) -> Result<()> {
    let temporary = temporary_path(path)?;
    create(&temporary, content, visibility)?;
    if let Err(e) = fs::rename(&temporary, path) {
        return Err(with_cleanup(e.into(), &temporary));
    }
    sys::sync_parent(path)
}

/// Removes a file left by a failed write, reporting it if that fails too: it may hold a
/// key.
fn with_cleanup(error: anyhow::Error, path: &Path) -> anyhow::Error {
    match fs::remove_file(path) {
        Ok(()) => error,
        Err(e) => error.context(format!(
            "and removing the incomplete file '{}' failed: {e}",
            path.display()
        )),
    }
}

/// A new name in the same directory, so the rename stays on one file system. Random,
/// so a file left by a crash cannot block the next attempt.
fn temporary_path(path: &Path) -> Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| anyhow!("'{}' is not a file path", path.display()))?;
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).map_err(|e| anyhow!("drawing a temporary file name: {e}"))?;
    let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let mut temporary = name.to_owned();
    temporary.push(format!(".{suffix}.tmp"));
    Ok(path.with_file_name(temporary))
}

/// Reads into one buffer allocated up front: growing a `Vec` would leave copies of the
/// content in freed memory that `Zeroizing` does not reach.
fn read_bounded(reader: &mut impl Read, max_size: usize) -> Result<Zeroizing<Vec<u8>>> {
    let mut buf = Zeroizing::new(vec![0u8; max_size + 1]);
    let mut len = 0;
    loop {
        let n = reader.read(&mut buf[len..])?;
        if n == 0 {
            break;
        }
        len += n;
    }
    if len > max_size {
        bail!("larger than {max_size} bytes");
    }
    // Truncating keeps the allocation, which `Zeroizing` clears in full on drop.
    buf.truncate(len);
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        fs::write(&path, vec![b'a'; MAX_FILE_SIZE]).unwrap();
        assert_eq!(
            ReadFile::read(&path).unwrap().content().len(),
            MAX_FILE_SIZE
        );
        fs::write(&path, vec![b'a'; MAX_FILE_SIZE + 1]).unwrap();
        assert!(ReadFile::read(&path).is_err());
    }

    #[test]
    fn create_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        create(&path, b"secret", Visibility::Private).unwrap();
        assert!(create(&path, b"other", Visibility::Private).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"secret");
    }

    #[test]
    fn replace_swaps_the_content_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        replace(&path, b"first", Visibility::Private).unwrap();
        replace(&path, b"second", Visibility::Private).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
