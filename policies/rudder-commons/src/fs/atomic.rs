// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use anyhow::Result;
use std::io::Write;
use std::path::Path;

/// Replace the content of `dst`, or create it. Readers see either the old or the new content.
///
/// The file is synced before replacement. On Unix, the parent directory is synced afterward.
///
/// The result is always a new file, with the permissions of any new file: nothing is copied from
/// the replaced file, as it can have been created by another user.
///
/// On Linux, the path of the directory is resolved by `safefs`, with
/// `TrustPolicy::CfengineCompatible`. In particular, paths going through untrusted symlinks are
/// refused.
pub fn atomic_write(dst: &Path, content: &[u8]) -> Result<()> {
    // Same mode as `File::create`, restricted by the umask
    replace(dst, content, 0o666, false)
}

/// Same as [`atomic_write`], for content that other users must not read, like reports and backups.
///
/// On Unix, only the owner can access the file. As it is a new file, a user who has already opened
/// the previous one cannot read the new content.
pub fn atomic_write_private(dst: &Path, content: &[u8]) -> Result<()> {
    replace(dst, content, 0o600, false)
}

/// Same as [`atomic_write`], for files that belong to Rudder.
///
/// On Linux, the path of the directory is resolved with `TrustPolicy::Strict`: directories that
/// other users could modify are refused.
///
/// On Unix, the file is created with `mode`, restricted by the umask. On Linux, a mode that allows
/// group or others to write is refused.
pub fn atomic_write_strict(dst: &Path, content: &[u8], mode: u32) -> Result<()> {
    replace(dst, content, mode, true)
}

#[cfg(target_os = "linux")]
fn replace(dst: &Path, content: &[u8], mode: u32, strict: bool) -> Result<()> {
    use crate::fs::safefs::{SafeDir, TrustPolicy};
    use uuid::Uuid;

    let policy = if strict {
        TrustPolicy::Strict
    } else {
        // The destination can legitimately be in a directory owned by any user
        TrustPolicy::CfengineCompatible
    };
    let (dir, name) = SafeDir::open_parent(dst, policy)?;
    // Not `tempfile`, as it works with paths: it would resolve the directory again to create, rename
    // and remove the file, and follow a symlink which has replaced it since it was checked.
    //
    // The name is unpredictable, so that users who can write to the directory cannot block the
    // creation by using it first.
    let tmp_name = format!(".{}.rudder_tmp", Uuid::new_v4());

    let mut tmp_file = dir.create_new(&tmp_name, mode)?;
    let result = tmp_file
        .write_all(content)
        .and_then(|()| tmp_file.sync_all())
        .map_err(anyhow::Error::from)
        .and_then(|()| Ok(dir.rename(&tmp_file, &tmp_name, name)?));
    if result.is_err() {
        // The first error is the interesting one
        let _ = dir.remove_file(&tmp_name);
    }
    result?;

    dir.sync()?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
#[cfg_attr(not(unix), allow(unused_variables))]
fn replace(dst: &Path, content: &[u8], mode: u32, _strict: bool) -> Result<()> {
    let mut builder = tempfile::Builder::new();
    builder.suffix(".rudder_tmp");
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(mode));

    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp_file = builder.tempfile_in(parent)?;
    tmp_file.write_all(content)?;
    tmp_file.as_file().sync_all()?;
    tmp_file.persist(dst)?;

    #[cfg(unix)]
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_diff() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("test_file.txt");
        let content = b"Hello, world!";
        atomic_write(&file_path, content).unwrap();
        let read_content = fs::read(&file_path).unwrap();
        assert_eq!(read_content, content);
    }

    #[test]
    fn it_does_not_reuse_a_planted_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let planted = dir.path().join("conf.rudder_tmp");
        fs::write(&planted, "planted").unwrap();

        atomic_write(&dir.path().join("conf.ini"), b"content").unwrap();

        assert_eq!(fs::read(&planted).unwrap(), b"planted");
    }

    #[cfg(unix)]
    #[test]
    fn it_does_not_write_through_a_planted_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        fs::write(&victim, "precious").unwrap();
        std::os::unix::fs::symlink(&victim, dir.path().join("conf.rudder_tmp")).unwrap();
        let dst = dir.path().join("conf.ini");

        atomic_write(&dst, b"content").unwrap();

        assert_eq!(fs::read(&victim).unwrap(), b"precious");
        assert!(fs::symlink_metadata(&dst).unwrap().is_file());
        assert_eq!(fs::read(&dst).unwrap(), b"content");
    }

    #[cfg(unix)]
    #[test]
    fn replacement_uses_file_creation_permissions() {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let reference = dir.path().join("reference");
        let expected = fs::File::create(reference)
            .unwrap()
            .metadata()
            .unwrap()
            .permissions();
        let dst = dir.path().join("conf.ini");
        fs::write(&dst, "old").unwrap();
        fs::set_permissions(&dst, Permissions::from_mode(0o700)).unwrap();

        atomic_write(&dst, b"content").unwrap();

        assert_eq!(fs::metadata(dst).unwrap().permissions(), expected);
    }

    #[cfg(unix)]
    #[test]
    fn private_content_is_only_accessible_to_the_owner() {
        use std::{fs::Permissions, io::Read, os::unix::fs::PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("existing");
        fs::write(&existing, "old").unwrap();
        fs::set_permissions(&existing, Permissions::from_mode(0o644)).unwrap();
        // Another user can have opened it before
        let mut reader = fs::File::open(&existing).unwrap();

        for path in [existing, dir.path().join("new")] {
            atomic_write_private(&path, b"private").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"private");
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{}", path.display());
        }

        let mut seen = String::new();
        reader.read_to_string(&mut seen).unwrap();
        assert_eq!(seen, "old");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn strict_write_refuses_directories_others_can_modify() {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), Permissions::from_mode(0o700)).unwrap();
        let dst = dir.path().join("key");
        atomic_write_strict(&dst, b"old", 0o600).unwrap();
        let mode = fs::metadata(&dst).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        // Refused, even if the directory is safe
        atomic_write_strict(&dst, b"new", 0o660).unwrap_err();

        fs::set_permissions(dir.path(), Permissions::from_mode(0o770)).unwrap();
        atomic_write_strict(&dst, b"new", 0o600).unwrap_err();
        assert_eq!(fs::read(&dst).unwrap(), b"old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

        atomic_write(&dst, b"new").unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
    }

    #[test]
    fn it_removes_the_temporary_file_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        // A file cannot replace a directory
        let dst = dir.path().join("conf");
        fs::create_dir(&dst).unwrap();

        atomic_write(&dst, b"content").unwrap_err();

        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn it_accepts_parent_dir_components() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();

        atomic_write(&dir.path().join("sub/../conf.ini"), b"content").unwrap();

        assert_eq!(fs::read(dir.path().join("conf.ini")).unwrap(), b"content");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn it_resolves_the_directory_with_safefs() {
        use crate::fs::safefs::SafeFsError;

        // Testing with untrusted symlinks requires another user, but the kernel would also
        // follow this one
        let dir = tempfile::tempdir().unwrap();
        let dst = Path::new("/proc/self/root")
            .join(dir.path().strip_prefix("/").unwrap())
            .join("conf.ini");

        let err = atomic_write(&dst, b"content").unwrap_err();

        assert!(matches!(
            err.downcast_ref(),
            Some(SafeFsError::ProcfsSymlink(_))
        ));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
