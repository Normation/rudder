// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Access to key and certificate files. On Linux, `safefs` refuses what another user could
//! have created or modified, parent directories included. Elsewhere it is plain `std` for
//! now, see DESIGN.md.
//!
//! To replace a file, use [`rudder_commons::fs::atomic_write_strict`].

#[cfg(not(target_os = "linux"))]
use std::fs::OpenOptions;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
#[cfg(unix)]
use std::{fs::Permissions, os::unix::fs::PermissionsExt};

use anyhow::{Result, bail};
#[cfg(target_os = "linux")]
use rudder_commons::fs::safefs::{SafeDir, SafeOpenOptions, TrustPolicy};
use zeroize::Zeroizing;

/// Unix mode of a public key or a certificate.
pub(crate) const PUBLIC_MODE: u32 = 0o644;
/// Unix mode of a private key.
pub(crate) const PRIVATE_MODE: u32 = 0o600;

pub(crate) fn read(path: &Path) -> Result<Zeroizing<Vec<u8>>> {
    read_to_end(open(path)?)
}

/// Same as [`read`], for a file that only its owner must be able to read.
pub(crate) fn read_private(path: &Path) -> Result<Zeroizing<Vec<u8>>> {
    let file = open(path)?;
    if !is_private(&file)? {
        bail!("group or others can access it");
    }
    read_to_end(file)
}

/// Makes sure that only its owner can access a file. Returns whether it had to be fixed.
pub(crate) fn make_private(path: &Path) -> Result<bool> {
    let file = open(path)?;
    if is_private(&file)? {
        return Ok(false);
    }
    #[cfg(unix)]
    file.set_permissions(Permissions::from_mode(PRIVATE_MODE))?;
    Ok(true)
}

/// Creates a file that only its owner can access. Fails if there is already anything there.
pub(crate) fn create_private(path: &Path, content: &[u8]) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        let (dir, name) = SafeDir::open_parent(path, TrustPolicy::Strict)?;
        let mut file = dir.create_new(name, PRIVATE_MODE)?;
        if let Err(e) = file.write_all(content).and_then(|()| file.sync_all()) {
            // An incomplete file would block the next creation
            let _ = dir.remove_file(name);
            return Err(e.into());
        }
        dir.sync()?;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, PRIVATE_MODE);
        options.open(path)?.write_all(content)?;
    }
    Ok(())
}

fn open(path: &Path) -> Result<File> {
    #[cfg(target_os = "linux")]
    let file = SafeOpenOptions::new(TrustPolicy::Strict).open(path)?;
    #[cfg(not(target_os = "linux"))]
    let file = File::open(path)?;
    Ok(file)
}

/// Cleared when dropped, as it may hold a private key.
fn read_to_end(mut file: File) -> Result<Zeroizing<Vec<u8>>> {
    let mut content = Zeroizing::new(Vec::new());
    file.read_to_end(&mut content)?;
    Ok(content)
}

#[cfg(unix)]
fn is_private(file: &File) -> Result<bool> {
    Ok(file.metadata()?.permissions().mode() & 0o077 == 0)
}

#[cfg(not(unix))]
fn is_private(_file: &File) -> Result<bool> {
    Ok(true)
}

/// A directory that others cannot modify, whatever the umask.
#[cfg(test)]
pub(crate) fn tempdir() -> tempfile::TempDir {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    builder.permissions(Permissions::from_mode(0o700));
    builder.tempdir().unwrap()
}

/// Writes a file as another program would have left it, whatever the umask.
#[cfg(test)]
pub(crate) fn write_with_mode(path: &Path, content: impl AsRef<[u8]>, _mode: u32) {
    std::fs::write(path, content).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(path, Permissions::from_mode(_mode)).unwrap();
}

#[cfg(all(test, unix))]
pub(crate) fn mode(path: &Path) -> u32 {
    path.metadata().unwrap().permissions().mode() & 0o777
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::{fs, os::unix::fs::symlink};

    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn only_reads_what_others_could_not_have_modified() {
        let dir = tempdir();
        let path = dir.path().join("file");
        for (file_mode, dir_mode, readable, private) in [
            (0o600, 0o700, true, true),
            (0o400, 0o755, true, true),
            (0o640, 0o700, true, false),
            (0o644, 0o755, true, false),
            (0o660, 0o700, false, false),
            (0o602, 0o700, false, false),
            (0o600, 0o770, false, false),
        ] {
            write_with_mode(&path, "content", file_mode);
            fs::set_permissions(dir.path(), Permissions::from_mode(dir_mode)).unwrap();
            let case = format!("file {file_mode:o} in {dir_mode:o}");
            assert_eq!(read(&path).is_ok(), readable, "{case}");
            assert_eq!(read_private(&path).is_ok(), private, "{case}");
            fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn makes_files_private_unless_others_could_have_modified_them() {
        let dir = tempdir();
        let path = dir.path().join("file");
        for (before, expected, after) in [
            (0o600, Some(false), 0o600),
            (0o400, Some(false), 0o400),
            (0o644, Some(true), 0o600),
            (0o666, None, 0o666),
        ] {
            write_with_mode(&path, "content", before);
            assert_eq!(make_private(&path).ok(), expected, "{before:o}");
            assert_eq!(mode(&path), after, "{before:o}");
            fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn creates_private_files_without_replacing_anything() {
        let dir = tempdir();
        let path = dir.path().join("file");
        create_private(&path, b"content").unwrap();
        assert_eq!(mode(&path), PRIVATE_MODE);
        assert_eq!(fs::read(&path).unwrap(), b"content");

        assert!(create_private(&path, b"other").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"content");

        // Nothing is created through a dangling symlink.
        let link = dir.path().join("link");
        let target = dir.path().join("target");
        symlink(&target, &link).unwrap();
        assert!(create_private(&link, b"content").is_err());
        assert!(!target.exists());
    }

    #[test]
    fn creates_nothing_where_others_can_write() {
        let dir = tempdir();
        fs::set_permissions(dir.path(), Permissions::from_mode(0o777)).unwrap();
        assert!(create_private(&dir.path().join("file"), b"content").is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
