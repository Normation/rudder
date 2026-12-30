// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! TOCTOU-safe wrappers for common filesystem operations.
//!
//! Paths are resolved one component at a time with `openat(2)`, always
//! relative to a file descriptor of the previously validated directory, so a
//! component cannot be swapped between the check and the use.
//!
//! # Security model
//!
//! An object is trusted when it is owned by root or by the effective UID.
//!
//! The following rules are always enforced:
//!
//! - Symlinks are resolved by this module rather than by the kernel. Each
//!   component is opened with `O_NOFOLLOW`; when it is a symlink, its target
//!   is read with `readlinkat(2)` and the link is followed only if:
//!   - with [`TrustPolicy::CfengineCompatible`], the symlink is trusted, or it has the same
//!     owner and the same group as its target. A file is never created
//!     through an untrusted dangling symlink, as the new file would be owned
//!     by the effective user;
//!   - with [`TrustPolicy::Strict`], the symlink itself is trusted, whoever owns its
//!     target.
//!
//!   At most [`MAX_SYMLINKS`] symlinks are followed.
//! - The final file must be a regular file.
//! - New files are created with `O_CREAT | O_EXCL`.
//!
//! # Strict policy
//!
//! With [`TrustPolicy::Strict`], the following checks are added:
//!
//! - Every traversed directory must be trusted and must not be writable by
//!   group or others, unless it has the sticky bit (e.g. `/tmp`).
//! - The final file, including a newly created one, must be trusted, must not
//!   be writable by group or others, and must not have other hard links.
//! - For relative paths, the current working directory is validated, but not
//!   its ancestors.
//!
//! # Differences from CFEngine
//!
//! [`TrustPolicy::CfengineCompatible`] applies CFEngine's symlink trust policy:
//! A link is followed if it is owned by root or by the effective user, or if it has the same owner
//! and group as its target. CFEngine lets the kernel follow links and then compares the ownership
//! of the name with the ownership of the opened object.
//! This module opens every component with O_NOFOLLOW and resolves links itself with readlinkat,
//! up to 40 links (the kernel's limit).
//!
//! [`TrustPolicy::Strict`] has no CFEngine equivalent. It requires every
//! symlink to be trusted, and requires every traversed directory and the final file to be trusted
//! and not writable by group or others (sticky directories excepted). It also rejects hard-linked
//! files. Paths containing `..` are also rejected. When another process creates the file at the same
//! moment, CFEngine retries up to 3 times and then fails with EACCES, but this module fails at once
//! with SafeFsError::Raced.
//!
//! # Examples
//!
//! Open an existing file read-only:
//!
//! ```no_run
//! use std::io::Read;
//! use rudder_module_type::safefs::{SafeOpenOptions, TrustPolicy};
//!
//! let mut content = String::new();
//! SafeOpenOptions::new(TrustPolicy::Strict)
//!     .open("/etc/hostname")?
//!     .read_to_string(&mut content)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Open read-write, creating the file with mode `0o640` if it is missing:
//!
//! ```no_run
//! use std::io::Write;
//! use rudder_module_type::safefs::{SafeOpenOptions, TrustPolicy};
//!
//! let mut file = SafeOpenOptions::new(TrustPolicy::Strict)
//!     .write(true)
//!     .truncate(true)
//!     .create(true)
//!     .mode(0o640)
//!     .open("/var/rudder/tmp/state.json")?;
//! file.write_all(b"{}")?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Handle a rejected path:
//!
//! ```no_run
//! use rudder_module_type::safefs::{SafeFsError, SafeOpenOptions, TrustPolicy};
//!
//! match SafeOpenOptions::new(TrustPolicy::Strict).open("/tmp/some/file") {
//!     Ok(_file) => { /* use the file */ }
//!     Err(SafeFsError::SymLinkNotOwned { path, owner, .. }) => {
//!         eprintln!("refusing untrusted symlink {} (uid {owner})", path.display());
//!     }
//!     Err(SafeFsError::WritableByOthers { path, .. }) => {
//!         eprintln!("{} can be modified by other users", path.display());
//!     }
//!     Err(e) => eprintln!("cannot open file: {e}"),
//! }
//! ```

#![cfg(target_os = "linux")]

use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    fs::{File, Permissions},
    os::{
        fd::OwnedFd,
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::PermissionsExt,
        },
    },
    path::{Component, Path, PathBuf},
};

use rustix::{
    fs::{CWD, FileType, Mode, OFlags, Stat, fstat, ftruncate, openat, readlinkat},
    io::Errno,
    process::{fchdir, getegid, geteuid},
};
use thiserror::Error;

/// Same limit as the Linux kernel (`MAXSYMLINKS`).
pub const MAX_SYMLINKS: u32 = 40;

const S_ISVTX: u32 = 0o1000;
const WRITABLE_BY_OTHERS: u32 = 0o022;

const PATH_FLAGS: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const DIR_FLAGS: OFlags = PATH_FLAGS.union(OFlags::DIRECTORY);

/// Which files, directories and symlinks are accepted. See the [module documentation](self).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustPolicy {
    /// Only use objects that no other user could have created or modified.
    ///
    /// For files that belong to Rudder.
    Strict,
    /// Only check the symlinks, like CFEngine does.
    ///
    /// For managed files, which can legitimately belong to any user.
    CfengineCompatible,
}

/// Paths are escaped in messages, as they can contain names chosen by untrusted users.
#[derive(Debug, Error)]
pub enum SafeFsError {
    #[error(
        "symlink {path:?} is owned by uid {owner}, expected root (0) or the effective user (uid {euid})"
    )]
    SymLinkNotOwned {
        path: PathBuf,
        owner: u32,
        euid: u32,
    },
    #[error(
        "symlink {path:?} (uid {link_owner}, gid {link_group}) does not have the same owner and group as its target (uid {target_owner}, gid {target_group})"
    )]
    SymLinkOwnerMismatch {
        path: PathBuf,
        link_owner: u32,
        link_group: u32,
        target_owner: u32,
        target_group: u32,
    },
    #[error(
        "{path:?} is owned by uid {owner}, expected root (0) or the effective user (uid {euid})"
    )]
    NotOwned {
        path: PathBuf,
        owner: u32,
        euid: u32,
    },
    #[error("{path:?} is writable by group or others (mode {:o})", .mode & 0o7777)]
    WritableByOthers { path: PathBuf, mode: u32 },
    #[error("{path:?} has {nlink} hard links, expected 1")]
    HardLinked { path: PathBuf, nlink: u64 },
    #[error("too many levels of symbolic links (>{MAX_SYMLINKS}) resolving {0:?}")]
    TooManySymlinks(PathBuf),
    #[error("path {0:?} has no filename")]
    PathHasNoFilename(PathBuf),
    #[error("{0:?} exists and is not a regular file")]
    NotFile(PathBuf),
    #[error("{0:?} is not a directory")]
    NotDirectory(PathBuf),
    #[error("invalid path component in {0:?}")]
    InvalidPathComponent(PathBuf),
    #[error("{0:?} was modified concurrently while being opened")]
    Raced(PathBuf),
    #[error("invalid open options: {0}")]
    InvalidOptions(&'static str),
    /// The message contains the I/O error, so it is not also exposed as a source, which would
    /// repeat it when printing the whole chain.
    #[error("could not access {path:?}: {error}")]
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
}

/// Attach the path to a system call error.
fn io_error(path: &Path) -> impl FnOnce(Errno) -> SafeFsError {
    move |errno| SafeFsError::Io {
        path: path.to_owned(),
        error: errno.into(),
    }
}

/// Builder for opening a file safely, modeled after [`std::fs::OpenOptions`].
///
/// Configure it with the chained setters, then call [`open`](Self::open).
/// Defaults: read-only, no creation, mode `0o600` for created files. The [`TrustPolicy`] has no
/// default.
///
/// Differences from [`std::fs::OpenOptions`]:
///
/// * `read` defaults to `true`, so [`new`](Self::new) alone opens the file
///   read-only.
///
/// # Example
///
/// ```
/// # use std::os::unix::fs::PermissionsExt;
/// use std::io::{Read, Write};
/// use rudder_module_type::safefs::{SafeOpenOptions, TrustPolicy};
///
/// # let dir = tempfile::tempdir()?;
/// # std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
/// let path = dir.path().join("config");
///
/// // Create the file and write to it.
/// let mut file = SafeOpenOptions::new(TrustPolicy::Strict)
///     .write(true)
///     .create(true)
///     .mode(0o600)
///     .open(&path)?;
/// file.write_all(b"hello")?;
///
/// // Re-open it read-only.
/// let mut content = String::new();
/// SafeOpenOptions::new(TrustPolicy::Strict)
///     .open(&path)?
///     .read_to_string(&mut content)?;
/// assert_eq!(content, "hello");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct SafeOpenOptions {
    read: bool,
    write: bool,
    truncate: bool,
    create: bool,
    mode: u32,
    policy: TrustPolicy,
}

impl SafeOpenOptions {
    pub fn new(policy: TrustPolicy) -> Self {
        Self {
            read: true,
            write: false,
            truncate: false,
            create: false,
            mode: 0o600,
            policy,
        }
    }

    pub fn read(&mut self, read: bool) -> &mut Self {
        self.read = read;
        self
    }

    pub fn write(&mut self, write: bool) -> &mut Self {
        self.write = write;
        self
    }

    pub fn truncate(&mut self, truncate: bool) -> &mut Self {
        self.truncate = truncate;
        self
    }

    pub fn create(&mut self, create: bool) -> &mut Self {
        self.create = create;
        self
    }

    pub fn mode(&mut self, mode: u32) -> &mut Self {
        self.mode = mode & 0o777;
        self
    }

    pub fn open<P: AsRef<Path>>(&self, path: P) -> Result<File, SafeFsError> {
        if !self.read && !self.write {
            return Err(SafeFsError::InvalidOptions("no read or write access"));
        }
        if self.truncate && !self.write {
            return Err(SafeFsError::InvalidOptions(
                "truncate requires write access",
            ));
        }
        self.open_as(path.as_ref(), geteuid().as_raw())
    }

    fn open_as(&self, path: &Path, euid: u32) -> Result<File, SafeFsError> {
        walk(path, self, WalkTarget::File, euid).map(File::from)
    }

    fn access_flags(&self) -> OFlags {
        match (self.read, self.write) {
            (true, true) => OFlags::RDWR,
            (false, true) => OFlags::WRONLY,
            _ => OFlags::RDONLY,
        }
    }
}

/// Open `path` read-write, creating it with `perms` if it does not exist.
///
/// Shortcut for
/// `SafeOpenOptions::new(policy).read(true).write(true).create(true).mode(perms.mode())`.
///
/// # Example
///
/// ```
/// use std::fs::Permissions;
/// use std::io::Write;
/// use std::os::unix::fs::PermissionsExt;
/// use rudder_module_type::safefs::{safe_open, TrustPolicy};
///
/// # let dir = tempfile::tempdir()?;
/// # std::fs::set_permissions(dir.path(), Permissions::from_mode(0o700))?;
/// let mut file = safe_open(
///     dir.path().join("state"),
///     &Permissions::from_mode(0o600),
///     TrustPolicy::Strict,
/// )?;
/// file.write_all(b"ok")?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn safe_open<P: AsRef<Path>>(
    path: P,
    perms: &Permissions,
    policy: TrustPolicy,
) -> Result<File, SafeFsError> {
    SafeOpenOptions::new(policy)
        .read(true)
        .write(true)
        .create(true)
        .mode(perms.mode())
        .open(path)
}

enum Step {
    Name(OsString),
    Parent,
    CheckLink { link: PathBuf, ids: (u32, u32) },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WalkTarget {
    Dir,
    File,
}

fn ids(st: &Stat) -> (u32, u32) {
    (st.st_uid, st.st_gid)
}

fn trusted(st: &Stat, euid: u32) -> bool {
    st.st_uid == 0 || st.st_uid == euid
}

fn check_link(
    link: &Path,
    link_ids: (u32, u32),
    target_ids: (u32, u32),
) -> Result<(), SafeFsError> {
    if link_ids != target_ids {
        return Err(SafeFsError::SymLinkOwnerMismatch {
            path: link.to_owned(),
            link_owner: link_ids.0,
            link_group: link_ids.1,
            target_owner: target_ids.0,
            target_group: target_ids.1,
        });
    }
    Ok(())
}

fn check_pending_links(
    pending: &VecDeque<Step>,
    target_ids: (u32, u32),
) -> Result<(), SafeFsError> {
    for step in pending {
        if let Step::CheckLink { link, ids } = step {
            check_link(link, *ids, target_ids)?;
        }
    }
    Ok(())
}

fn check_strict(st: &Stat, path: &Path, euid: u32) -> Result<(), SafeFsError> {
    if !trusted(st, euid) {
        return Err(SafeFsError::NotOwned {
            path: path.to_owned(),
            owner: st.st_uid,
            euid,
        });
    }
    let is_dir = FileType::from_raw_mode(st.st_mode) == FileType::Directory;
    let sticky_dir = is_dir && st.st_mode & S_ISVTX != 0;
    if st.st_mode & WRITABLE_BY_OTHERS != 0 && !sticky_dir {
        return Err(SafeFsError::WritableByOthers {
            path: path.to_owned(),
            mode: st.st_mode,
        });
    }
    #[allow(clippy::useless_conversion)]
    let nlink = u64::from(st.st_nlink);
    if !is_dir && nlink > 1 {
        return Err(SafeFsError::HardLinked {
            path: path.to_owned(),
            nlink,
        });
    }
    Ok(())
}

fn fstat_at_path(fd: &OwnedFd, shown: &Path) -> Result<Stat, SafeFsError> {
    fstat(fd).map_err(io_error(shown))
}

fn open_start(start: &str, opts: &SafeOpenOptions, euid: u32) -> Result<OwnedFd, SafeFsError> {
    let path = Path::new(start);
    let fd = openat(CWD, start, DIR_FLAGS, Mode::empty()).map_err(io_error(path))?;
    if opts.policy == TrustPolicy::Strict {
        check_strict(&fstat_at_path(&fd, path)?, path, euid)?;
    }
    Ok(fd)
}

fn reopen_file(
    dir: &OwnedFd,
    name: &OsStr,
    expected: &Stat,
    shown: &Path,
    opts: &SafeOpenOptions,
) -> Result<OwnedFd, SafeFsError> {
    let flags = opts.access_flags()
        | OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | OFlags::NOCTTY
        | OFlags::NONBLOCK;
    let fd = openat(dir, name, flags, Mode::empty()).map_err(io_error(shown))?;
    let st = fstat_at_path(&fd, shown)?;
    if (st.st_dev, st.st_ino) != (expected.st_dev, expected.st_ino) {
        return Err(SafeFsError::Raced(shown.to_owned()));
    }
    if opts.truncate {
        ftruncate(&fd, 0).map_err(io_error(shown))?;
    }
    Ok(fd)
}

fn create_file(
    dir: &OwnedFd,
    name: &OsStr,
    shown: &Path,
    opts: &SafeOpenOptions,
    euid: u32,
) -> Result<OwnedFd, SafeFsError> {
    let flags = opts.access_flags()
        | OFlags::CREATE
        | OFlags::EXCL
        | OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | OFlags::NOCTTY;
    let fd = match openat(dir, name, flags, Mode::from_raw_mode(opts.mode)) {
        Ok(fd) => fd,
        Err(Errno::EXIST) => return Err(SafeFsError::Raced(shown.to_owned())),
        Err(e) => return Err(io_error(shown)(e)),
    };
    if opts.policy == TrustPolicy::Strict {
        check_strict(&fstat_at_path(&fd, shown)?, shown, euid)?;
    }
    Ok(fd)
}

/// `euid` is the identity used for trust decisions. It is always the effective UID, except in
/// tests, where it allows testing files owned by another user without being root.
fn walk(
    path: &Path,
    opts: &SafeOpenOptions,
    target: WalkTarget,
    euid: u32,
) -> Result<OwnedFd, SafeFsError> {
    let mut pending = VecDeque::new();
    for comp in path.components() {
        match comp {
            Component::Normal(name) => pending.push_back(Step::Name(name.to_owned())),
            Component::CurDir | Component::RootDir => {}
            Component::ParentDir | Component::Prefix(_) => {
                return Err(SafeFsError::InvalidPathComponent(path.to_owned()));
            }
        }
    }

    if target == WalkTarget::File {
        if pending.is_empty() {
            return Err(SafeFsError::PathHasNoFilename(path.to_owned()));
        }
        if path.as_os_str().as_bytes().ends_with(b"/") {
            return Err(SafeFsError::InvalidPathComponent(path.to_owned()));
        }
    }

    let start = if path.has_root() { "/" } else { "." };
    let mut cur = open_start(start, opts, euid)?;
    let mut shown = PathBuf::from(start);
    let mut links = 0;

    while let Some(step) = pending.pop_front() {
        let name = match step {
            Step::CheckLink {
                link,
                ids: link_ids,
            } => {
                check_link(&link, link_ids, ids(&fstat_at_path(&cur, &shown)?))?;
                continue;
            }
            Step::Parent => {
                match shown.components().next_back() {
                    Some(Component::Normal(_)) => {
                        shown.pop();
                    }
                    _ => shown.push(".."),
                }
                cur = openat(&cur, "..", DIR_FLAGS, Mode::empty()).map_err(io_error(&shown))?;
                if opts.policy == TrustPolicy::Strict {
                    check_strict(&fstat_at_path(&cur, &shown)?, &shown, euid)?;
                }
                continue;
            }
            Step::Name(name) => name,
        };
        shown.push(&name);

        let last = !pending
            .iter()
            .any(|s| matches!(s, Step::Name(_) | Step::Parent));
        let want_file = last && target == WalkTarget::File;

        let fd = match openat(&cur, &name, PATH_FLAGS, Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NOENT) if want_file && opts.create => {
                check_pending_links(&pending, (euid, getegid().as_raw()))?;
                return create_file(&cur, &name, &shown, opts, euid);
            }
            Err(e) => return Err(io_error(&shown)(e)),
        };
        let st = fstat_at_path(&fd, &shown)?;

        match FileType::from_raw_mode(st.st_mode) {
            FileType::Symlink => {
                if !trusted(&st, euid) {
                    if opts.policy == TrustPolicy::Strict {
                        return Err(SafeFsError::SymLinkNotOwned {
                            path: shown,
                            owner: st.st_uid,
                            euid,
                        });
                    }
                    pending.push_front(Step::CheckLink {
                        link: shown.clone(),
                        ids: ids(&st),
                    });
                }
                links += 1;
                if links > MAX_SYMLINKS {
                    return Err(SafeFsError::TooManySymlinks(path.to_owned()));
                }
                let link_target = readlinkat(&fd, "", Vec::new()).map_err(io_error(&shown))?;
                let link_target = PathBuf::from(OsString::from_vec(link_target.into_bytes()));

                shown.pop();
                if link_target.has_root() {
                    cur = open_start("/", opts, euid)?;
                    shown = PathBuf::from("/");
                }
                for comp in link_target.components().rev() {
                    match comp {
                        Component::Normal(n) => pending.push_front(Step::Name(n.to_owned())),
                        Component::ParentDir => pending.push_front(Step::Parent),
                        _ => {}
                    }
                }
            }
            FileType::Directory if !want_file => {
                if opts.policy == TrustPolicy::Strict {
                    check_strict(&st, &shown, euid)?;
                }
                cur = fd;
            }
            FileType::RegularFile if want_file => {
                if opts.policy == TrustPolicy::Strict {
                    check_strict(&st, &shown, euid)?;
                }
                check_pending_links(&pending, ids(&st))?;
                return reopen_file(&cur, &name, &st, &shown, opts);
            }
            _ if want_file => return Err(SafeFsError::NotFile(shown)),
            _ => return Err(SafeFsError::NotDirectory(shown)),
        }
    }

    match target {
        WalkTarget::Dir => openat(
            &cur,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(io_error(&shown)),
        WalkTarget::File => Err(SafeFsError::NotFile(path.to_owned())),
    }
}

/// Change the current working directory.
///
/// # Example
///
/// ```
/// use std::fs::Permissions;
/// use std::os::unix::fs::PermissionsExt;
/// use rudder_module_type::safefs::{safe_chdir, TrustPolicy};
///
/// # let dir = tempfile::tempdir()?;
/// # std::fs::set_permissions(dir.path(), Permissions::from_mode(0o700))?;
/// # std::fs::create_dir(dir.path().join("work"))?;
/// safe_chdir(dir.path().join("work"), TrustPolicy::Strict)?;
/// assert_eq!(
///     std::env::current_dir()?,
///     dir.path().join("work").canonicalize()?
/// );
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn safe_chdir<P: AsRef<Path>>(path: P, policy: TrustPolicy) -> Result<(), SafeFsError> {
    let path = path.as_ref();
    let fd = walk(
        path,
        &SafeOpenOptions::new(policy),
        WalkTarget::Dir,
        geteuid().as_raw(),
    )?;
    fchdir(fd).map_err(io_error(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs::{self, File, Permissions};
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, lchown, symlink};

    use tempfile::TempDir;

    fn tmp() -> TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::set_permissions(tmp.path(), Permissions::from_mode(0o700)).unwrap();
        tmp
    }

    fn create_file(tmp: &TempDir, name: &str, mode: u32) -> PathBuf {
        let path = tmp.path().join(name);
        File::create(&path).unwrap().write_all(b"data").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
        path
    }

    fn create_dir(tmp: &TempDir, name: &str, mode: u32) -> PathBuf {
        let path = tmp.path().join(name);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
        path
    }

    fn strict() -> SafeOpenOptions {
        SafeOpenOptions::new(TrustPolicy::Strict)
    }

    fn compatible() -> SafeOpenOptions {
        SafeOpenOptions::new(TrustPolicy::CfengineCompatible)
    }

    /// A user who does not own the files created by the tests.
    fn other_user() -> u32 {
        geteuid().as_raw() + 1
    }

    /// Make sure `other_user` does not trust `path`: root is always trusted, so files created by
    /// tests running as root need another owner.
    fn untrust(path: &Path) {
        if geteuid().is_root() {
            lchown(path, Some(4242), Some(4242)).unwrap();
        }
    }

    fn create_link(tmp: &TempDir, name: &str, target: impl AsRef<Path>) -> PathBuf {
        let path = tmp.path().join(name);
        symlink(target, &path).unwrap();
        path
    }

    fn content(mut file: File) -> String {
        let mut content = String::new();
        file.read_to_string(&mut content).unwrap();
        content
    }

    #[test]
    fn opens_regular_file() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        let mut content = String::new();
        compatible()
            .open(&path)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "data");
    }

    #[test]
    fn missing_component_is_reported() {
        let tmp = tmp();
        let missing = tmp.path().join("missing");
        let err = compatible().open(missing.join("file")).unwrap_err();
        assert!(err.to_string().contains(&format!("{missing:?}")), "{err}");
        assert!(matches!(
            err,
            SafeFsError::Io { path, error } if path == missing && error.kind() == ErrorKind::NotFound
        ));
    }

    #[test]
    fn escapes_paths_in_errors() {
        let tmp = tmp();
        let err = compatible().open(tmp.path().join("a\nb")).unwrap_err();
        assert!(!err.to_string().contains('\n'));
    }

    #[test]
    fn rejects_invalid_options() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        for opts in [compatible().read(false), compatible().truncate(true)] {
            let err = opts.open(&path).unwrap_err();
            assert!(matches!(err, SafeFsError::InvalidOptions(_)));
        }
        assert_eq!(fs::read(&path).unwrap(), b"data");
    }

    #[test]
    fn creates_file_with_mode() {
        let tmp = tmp();
        let path = tmp.path().join("new");
        safe_open(&path, &Permissions::from_mode(0o600), TrustPolicy::Strict).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    }

    #[test]
    fn truncates_file() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        compatible()
            .write(true)
            .truncate(true)
            .open(&path)
            .unwrap()
            .write_all(b"ab")
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
    }

    #[test]
    fn strict_rejects_writable_file() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o666);
        let err = strict().open(&path).unwrap_err();
        assert!(matches!(err, SafeFsError::WritableByOthers { .. }));
        compatible().open(&path).unwrap();
    }

    #[test]
    fn strict_rejects_writable_directory() {
        let tmp = tmp();
        create_dir(&tmp, "dir", 0o777);
        let path = create_file(&tmp, "dir/file", 0o600);
        let err = strict().open(&path).unwrap_err();
        assert!(matches!(err, SafeFsError::WritableByOthers { .. }));
    }

    #[test]
    fn strict_accepts_sticky_directory() {
        let tmp = tmp();
        create_dir(&tmp, "dir", 0o1777);
        let path = create_file(&tmp, "dir/file", 0o600);
        strict().open(&path).unwrap();
    }

    #[test]
    fn strict_rejects_hardlinked_file() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        fs::hard_link(&path, tmp.path().join("other")).unwrap();
        let err = strict().open(&path).unwrap_err();
        assert!(matches!(err, SafeFsError::HardLinked { nlink: 2, .. }));
    }

    #[test]
    fn rejects_directory() {
        let tmp = tmp();
        let path = create_dir(&tmp, "dir", 0o700);
        let err = compatible().open(&path).unwrap_err();
        assert!(matches!(err, SafeFsError::NotFile(_)));
    }

    #[test]
    fn rejects_parent_dir_component() {
        let tmp = tmp();
        create_dir(&tmp, "dir", 0o700);
        create_file(&tmp, "file", 0o600);
        let err = compatible()
            .open(tmp.path().join("dir/../file"))
            .unwrap_err();
        assert!(matches!(err, SafeFsError::InvalidPathComponent(_)));
    }

    #[test]
    fn chdir_enters_directory() {
        let tmp = tmp();
        let dir = create_dir(&tmp, "dir", 0o700);
        let saved = std::env::current_dir().unwrap();
        safe_chdir(&dir, TrustPolicy::CfengineCompatible).unwrap();
        let cwd = std::env::current_dir().unwrap();
        std::env::set_current_dir(saved).unwrap();
        assert_eq!(cwd, dir.canonicalize().unwrap());
    }

    #[test]
    fn chdir_rejects_file() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        let err = safe_chdir(&path, TrustPolicy::CfengineCompatible).unwrap_err();
        assert!(matches!(err, SafeFsError::NotDirectory(_)));
    }

    #[test]
    fn follows_trusted_symlinks() {
        let tmp = tmp();
        let file = create_file(&tmp, "file", 0o600);
        create_dir(&tmp, "dir", 0o700);
        create_link(&tmp, "dir/up", "../file");
        create_link(&tmp, "relative", "file");
        create_link(&tmp, "absolute", &file);
        create_link(&tmp, "parent", "dir/../file");
        create_link(&tmp, "chain", "dir/up");
        create_link(&tmp, "to_dir", "dir");

        for name in ["relative", "absolute", "parent", "chain", "to_dir/up"] {
            let path = tmp.path().join(name);
            assert_eq!(content(compatible().open(&path).unwrap()), "data");
            assert_eq!(content(strict().open(&path).unwrap()), "data");
        }
    }

    #[test]
    fn follows_untrusted_symlink_to_same_owner() {
        let tmp = tmp();
        untrust(&create_file(&tmp, "file", 0o644));
        let link = create_link(&tmp, "link", "file");
        untrust(&link);
        let file = compatible().open_as(&link, other_user()).unwrap();
        assert_eq!(content(file), "data");
    }

    #[test]
    fn rejects_untrusted_symlink_to_another_owner() {
        let tmp = tmp();
        // Owned by root
        let link = create_link(&tmp, "link", "/etc/passwd");
        let to_dir = create_link(&tmp, "to_dir", "/etc");
        let chain = create_link(&tmp, "chain", "link");
        for path in [&link, &to_dir, &chain] {
            untrust(path);
        }

        for path in [link, to_dir.join("passwd"), chain] {
            let err = compatible().open_as(&path, other_user()).unwrap_err();
            assert!(
                matches!(err, SafeFsError::SymLinkOwnerMismatch { .. }),
                "{err}"
            );
        }
    }

    #[test]
    fn symlink_must_have_the_owner_and_group_of_its_target() {
        let link = Path::new("link");
        assert!(check_link(link, (1000, 1000), (1000, 1000)).is_ok());
        assert!(check_link(link, (1000, 1000), (1000, 0)).is_err());
        assert!(check_link(link, (1000, 1000), (0, 1000)).is_err());
    }

    #[test]
    fn strict_rejects_untrusted_symlink() {
        // The parent directories must be trusted, so the link has to be directly in `/tmp`
        let link = tempfile::Builder::new()
            .make_in("/tmp", |path| symlink("/etc/passwd", path))
            .unwrap();
        untrust(link.path());
        let err = strict().open_as(link.path(), other_user()).unwrap_err();
        assert!(matches!(err, SafeFsError::SymLinkNotOwned { .. }), "{err}");
    }

    #[test]
    fn creates_through_trusted_dangling_symlink() {
        let tmp = tmp();
        let link = create_link(&tmp, "link", "new");
        compatible().write(true).create(true).open(&link).unwrap();
        assert!(tmp.path().join("new").is_file());
    }

    #[test]
    fn does_not_create_through_untrusted_dangling_symlink() {
        let tmp = tmp();
        let link = create_link(&tmp, "link", "new");
        untrust(&link);
        compatible()
            .write(true)
            .create(true)
            .open_as(&link, other_user())
            .unwrap_err();
        assert!(!tmp.path().join("new").exists());
    }

    #[test]
    fn limits_the_number_of_symlinks() {
        let tmp = tmp();
        create_file(&tmp, "0", 0o600);
        for i in 1..=MAX_SYMLINKS + 1 {
            create_link(&tmp, &i.to_string(), (i - 1).to_string());
        }
        let open = |i: u32| compatible().open(tmp.path().join(i.to_string()));
        open(MAX_SYMLINKS).unwrap();
        let err = open(MAX_SYMLINKS + 1).unwrap_err();
        assert!(matches!(err, SafeFsError::TooManySymlinks(_)));

        let link = create_link(&tmp, "loop", "loop");
        let err = compatible().open(link).unwrap_err();
        assert!(matches!(err, SafeFsError::TooManySymlinks(_)));
    }

    #[test]
    fn rejects_symlink_to_directory() {
        let tmp = tmp();
        create_dir(&tmp, "dir", 0o700);
        for target in ["dir", "/", "."] {
            let link = create_link(&tmp, &format!("to_{}", target.len()), target);
            let err = compatible().open(&link).unwrap_err();
            assert!(matches!(err, SafeFsError::NotFile(_)));
            fs::remove_file(link).unwrap();
        }
    }
}
