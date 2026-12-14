// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Unix permissions: owner and mode bits.

use std::{
    fs::{File, Metadata},
    os::unix::fs::MetadataExt,
    path::Path,
};

use anyhow::{Result, bail};
use rustix::fs::{Mode, OFlags};

use super::Visibility;

const ROOT: u32 = 0;
const GROUP_OTHER_WRITE: u32 = 0o022;
const GROUP_OTHER_ANY: u32 = 0o077;

/// Who could read or replace a file.
pub(super) struct FileAccess {
    owner: u32,
    mode: u32,
}

impl FileAccess {
    fn of(metadata: &Metadata) -> Result<Self> {
        if !metadata.is_file() {
            bail!("not a regular file");
        }
        Ok(Self {
            owner: metadata.uid(),
            mode: metadata.mode() & 0o7777,
        })
    }

    pub(super) fn check(&self, visibility: Visibility) -> Result<()> {
        self.check_for(visibility, rustix::process::geteuid().as_raw())
    }

    fn check_for(&self, visibility: Visibility, current_user: u32) -> Result<()> {
        if self.owner != ROOT && self.owner != current_user {
            bail!(
                "owned by uid {}, expected root or the current user (uid {current_user})",
                self.owner
            );
        }
        let (forbidden, expected) = match visibility {
            Visibility::Private => (GROUP_OTHER_ANY, "only its owner can access it"),
            Visibility::Public => (GROUP_OTHER_WRITE, "only its owner can modify it"),
        };
        if self.mode & forbidden != 0 {
            bail!(
                "mode is {:04o}, expected a mode where {expected}",
                self.mode
            );
        }
        Ok(())
    }
}

pub(super) fn open_read(path: &Path) -> Result<(File, FileAccess)> {
    let fd = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    let access = FileAccess::of(&file.metadata()?)?;
    Ok((file, access))
}

/// Mode `0600` for a secret, `0644` otherwise; the umask can only narrow it.
pub(super) fn create_new(path: &Path, visibility: Visibility) -> Result<File> {
    let mode = match visibility {
        Visibility::Private => Mode::from_raw_mode(0o600),
        Visibility::Public => Mode::from_raw_mode(0o644),
    };
    let fd = rustix::fs::open(
        path,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        mode,
    )?;
    Ok(File::from(fd))
}

/// Makes a rename in the directory durable.
pub(super) fn sync_parent(path: &Path) -> Result<()> {
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let fd = rustix::fs::open(
        parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    rustix::fs::fsync(fd)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        fs::{self, Permissions},
        os::unix::fs::{PermissionsExt, symlink},
    };

    use super::{
        super::{ReadFile, create, replace},
        *,
    };

    const ME: u32 = 1000;

    fn check(owner: u32, mode: u32, visibility: Visibility) -> Result<()> {
        FileAccess { owner, mode }.check_for(visibility, ME)
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn private_files_are_accessible_by_their_owner_only() {
        for mode in [0o600, 0o400, 0o700] {
            check(ME, mode, Visibility::Private).unwrap();
        }
        for mode in [0o640, 0o604, 0o620, 0o644, 0o610] {
            assert!(check(ME, mode, Visibility::Private).is_err(), "{mode:o}");
        }
    }

    #[test]
    fn public_files_are_writable_by_their_owner_only() {
        for mode in [0o644, 0o600, 0o444] {
            check(ME, mode, Visibility::Public).unwrap();
        }
        for mode in [0o664, 0o646, 0o666] {
            assert!(check(ME, mode, Visibility::Public).is_err(), "{mode:o}");
        }
    }

    #[test]
    fn owner_is_root_or_the_current_user() {
        check(ROOT, 0o600, Visibility::Private).unwrap();
        check(ME, 0o600, Visibility::Private).unwrap();
        let err = check(1001, 0o600, Visibility::Private).unwrap_err();
        assert!(err.to_string().contains("uid 1001"), "{err}");
    }

    #[test]
    fn read_refuses_symlinks_and_directories() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::write(&target, "key").unwrap();
        let link = dir.path().join("link");
        symlink(&target, &link).unwrap();

        assert!(ReadFile::read(&link).is_err());
        assert!(ReadFile::read(dir.path()).is_err());
        assert_eq!(ReadFile::read(&target).unwrap().content(), b"key");
    }

    #[test]
    fn read_takes_permissions_from_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        fs::write(&path, "key").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();

        let file = ReadFile::read(&path).unwrap();
        file.check_access(Visibility::Public).unwrap();
        assert!(file.check_access(Visibility::Private).is_err());
    }

    #[test]
    fn create_sets_the_mode_and_refuses_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("private");
        let public = dir.path().join("public");
        create(&private, b"secret", Visibility::Private).unwrap();
        create(&public, b"key", Visibility::Public).unwrap();
        assert_eq!(mode(&private), 0o600);
        // The umask may remove bits, never add them.
        assert_eq!(mode(&public) & !0o644, 0);

        let link = dir.path().join("link");
        symlink(dir.path().join("target"), &link).unwrap();
        assert!(create(&link, b"secret", Visibility::Private).is_err());
        assert!(!dir.path().join("target").exists());
    }

    #[test]
    fn replace_sets_new_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        replace(&path, b"new", Visibility::Private).unwrap();
        assert_eq!(mode(&path), 0o600);
    }
}
