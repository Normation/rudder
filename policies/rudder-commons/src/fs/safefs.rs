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
//! - In [shared directories](#shared-directories), entries planted by other users are refused.
//! - Symlinks located in procfs are refused. Some of them, like `/proc/<pid>/root`, lead to another
//!   mount namespace, but their text does not say it. This includes `/proc/self`, and the
//!   paths that go through it, like `/etc/mtab` or `/dev/stdin`.
//! - The final file must be a regular file.
//! - New files are created with `O_CREAT | O_EXCL`.
//! - `..` is resolved like the kernel does: it is the parent of the directory that has been reached,
//!   after following symlinks. With [`TrustPolicy::Strict`], it is only allowed in the target of
//!   symlinks.
//!
//! ## Shared directories
//!
//! A shared directory has the sticky bit and is writable by group or others, like `/tmp`. Anyone can
//! create an entry there before we do, in order to choose where we write.
//!
//! In these directories, a symlink, or an existing file opened with write access or with `create`,
//! must:
//!
//! - be owned by root, by the effective user or by the owner of the directory;
//! - have a single hard link, as a hard link to a file or symlink owned by root is also owned by
//!   root.
//!
//! These rules are close to the `fs.protected_symlinks`, `fs.protected_regular` and
//! `fs.protected_hardlinks` sysctls, but they apply whatever the value of the sysctls. The kernel
//! does not apply the first two for us, as we resolve symlinks ourselves and do not use `O_CREAT` on
//! existing files.
//!
//! Opening another user's file read-only is still allowed by [`TrustPolicy::CfengineCompatible`]:
//! do not trust its content.
//!
//! # Strict policy
//!
//! With [`TrustPolicy::Strict`], the following checks are added:
//!
//! - Every traversed directory must be trusted and must not be writable by
//!   group or others, unless it has the sticky bit (e.g. `/tmp`). This refuses `/var/log` on Ubuntu,
//!   as it is writable by the `syslog` group.
//! - The final file, including a newly created one, must be trusted, must not
//!   be writable by group or others, and must not have other hard links.
//! - For relative paths, the current working directory is validated, but not
//!   its ancestors.
//!
//! # Differences from CFEngine
//!
//! [`TrustPolicy::CfengineCompatible`] applies the symlink policy of CFEngine's `safe_open`, but it is
//! **stricter than CFEngine** on some points. A policy that works with a CFEngine promise can hence be
//! refused here:
//!
//! | Case | CFEngine | This module |
//! |---|---|---|
//! | Write to another user's file in a shared directory like `/tmp` | Allowed | Refused, unless it belongs to the owner of the directory |
//! | Follow another user's symlink in a shared directory, to a file of the same user | Depends on `fs.protected_symlinks` | Refused, unless it belongs to the owner of the directory |
//! | Write to a hard-linked file, or follow a hard-linked symlink, in a shared directory | Allowed | Refused |
//! | Symlinks located in procfs | Followed | Refused |
//!
//! Outside of shared directories, for example in the home directory of a user, files and symlinks are
//! accepted under the same ownership rules as CFEngine.
//!
//! [`TrustPolicy::Strict`] has no CFEngine equivalent.
//!
//! # Examples
//!
//! Open an existing file read-only:
//!
//! ```no_run
//! use std::io::Read;
//! use rudder_commons::fs::safefs::{SafeOpenOptions, TrustPolicy};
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
//! use rudder_commons::fs::safefs::{SafeOpenOptions, TrustPolicy};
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
//! use rudder_commons::fs::safefs::{SafeFsError, SafeOpenOptions, TrustPolicy};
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
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::PermissionsExt,
        },
    },
    path::{Component, Path, PathBuf},
};

use rustix::{
    fs::{
        AtFlags, CWD, FileType, Mode, OFlags, PROC_SUPER_MAGIC, Stat, fcntl_setfl, fstat, fstatfs,
        fsync, ftruncate, openat, readlinkat, renameat, statat, unlinkat,
    },
    io::Errno,
    process::{fchdir, getegid, geteuid},
};
use thiserror::Error;

/// Same limit as the Linux kernel (`MAXSYMLINKS`).
pub const MAX_SYMLINKS: u32 = 40;

/// Same limit as CFEngine.
const MAX_CREATE_ATTEMPTS: u32 = 3;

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
    /// Follow the symlinks that CFEngine follows, and allow files owned by any user.
    ///
    /// For managed files, which can legitimately belong to any user. This is stricter than CFEngine
    /// in directories like `/tmp`, see [the differences](self#differences-from-cfengine).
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
    #[error(
        "{path:?} is owned by uid {owner} in a directory shared with other users, expected root (0), the effective user (uid {euid}) or the owner of the directory"
    )]
    UntrustedInSharedDirectory {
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
    #[error("refusing to follow {0:?}, as it is a symbolic link in procfs")]
    ProcfsSymlink(PathBuf),
    #[error("path {0:?} has no filename")]
    PathHasNoFilename(PathBuf),
    #[error("{0:?} exists and is not a regular file")]
    NotFile(PathBuf),
    #[error("{0:?} is not a directory")]
    NotDirectory(PathBuf),
    #[error("invalid path component in {0:?}")]
    InvalidPathComponent(PathBuf),
    #[error("{0:?} was modified concurrently")]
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
/// use rudder_commons::fs::safefs::{SafeOpenOptions, TrustPolicy};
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
        if self.create {
            check_create_mode(self.policy, self.mode)?;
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
/// use rudder_commons::fs::safefs::{safe_open, TrustPolicy};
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
    if !is_dir {
        check_single_link(st, path)?;
    }
    Ok(())
}

fn check_single_link(st: &Stat, path: &Path) -> Result<(), SafeFsError> {
    #[allow(clippy::useless_conversion)]
    let nlink = u64::from(st.st_nlink);
    if nlink > 1 {
        return Err(SafeFsError::HardLinked {
            path: path.to_owned(),
            nlink,
        });
    }
    Ok(())
}

/// The strict policy would refuse such a file, but only once it has been created.
fn check_create_mode(policy: TrustPolicy, mode: u32) -> Result<(), SafeFsError> {
    if policy == TrustPolicy::Strict && mode & WRITABLE_BY_OTHERS != 0 {
        return Err(SafeFsError::InvalidOptions(
            "the strict policy does not allow creating files writable by group or others",
        ));
    }
    Ok(())
}

/// See [shared directories](self#shared-directories).
fn check_shared_dir_entry(
    dir: &Stat,
    entry: &Stat,
    path: &Path,
    euid: u32,
) -> Result<(), SafeFsError> {
    let shared = dir.st_mode & S_ISVTX != 0 && dir.st_mode & WRITABLE_BY_OTHERS != 0;
    if !shared {
        return Ok(());
    }
    if !trusted(entry, euid) && entry.st_uid != dir.st_uid {
        return Err(SafeFsError::UntrustedInSharedDirectory {
            path: path.to_owned(),
            owner: entry.st_uid,
            euid,
        });
    }
    check_single_link(entry, path)
}

/// Whether the path, or symlink target, can only be a directory.
fn requires_directory(path: &Path) -> bool {
    // `Path::components` ignores these
    let path = path.as_os_str().as_bytes();
    path.ends_with(b"/") || path.ends_with(b"/.")
}

fn is_procfs(dir: &OwnedFd) -> Result<bool, Errno> {
    let stat = match fstatfs(dir) {
        // `O_PATH` descriptors are only supported since Linux 3.12
        Err(Errno::BADF) => fstatfs(openat(
            dir,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?),
        result => result,
    }?;
    Ok(stat.f_type == PROC_SUPER_MAGIC)
}

fn fstat_at_path(fd: impl AsFd, shown: &Path) -> Result<Stat, SafeFsError> {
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

/// Open a component without following it if it is a symlink.
fn open_component(dir: &OwnedFd, name: &OsStr, want_file: bool) -> Result<OwnedFd, Errno> {
    if !want_file {
        // `O_PATH` only triggers automounts when used with `O_DIRECTORY`
        match openat(dir, name, DIR_FLAGS, Mode::empty()) {
            // Can be a symlink
            Err(Errno::NOTDIR) => {}
            result => return result,
        }
    }
    openat(dir, name, PATH_FLAGS, Mode::empty())
}

/// Open the file for I/O, after it has been checked through the `O_PATH` descriptor `checked`.
fn reopen_file(
    checked: &OwnedFd,
    dir: &OwnedFd,
    name: &OsStr,
    shown: &Path,
    opts: &SafeOpenOptions,
) -> Result<OwnedFd, SafeFsError> {
    let flags = opts.access_flags() | OFlags::CLOEXEC | OFlags::NOCTTY;
    let fd = match proc_fd_dir() {
        // Opens the checked file, even if `name` is now something else
        Some(proc_fd) => {
            let link = checked.as_raw_fd().to_string();
            openat(proc_fd, link, flags, Mode::empty()).map_err(io_error(shown))?
        }
        None => open_by_name(dir, name, flags, shown)?,
    };
    // `checked` is still open, so its inode number cannot have been reused
    check_same_file(
        &fstat_at_path(checked, shown)?,
        &fstat_at_path(&fd, shown)?,
        shown,
    )?;
    if opts.truncate {
        ftruncate(&fd, 0).map_err(io_error(shown))?;
    }
    Ok(fd)
}

/// `/proc/self/fd`, when it is really in procfs: it can be missing, or be a regular directory, in a
/// custom root.
fn proc_fd_dir() -> Option<OwnedFd> {
    let dir = openat(CWD, "/proc/self/fd", DIR_FLAGS, Mode::empty()).ok()?;
    is_procfs(&dir).ok()?.then_some(dir)
}

fn check_same_file(expected: &Stat, actual: &Stat, shown: &Path) -> Result<(), SafeFsError> {
    if (actual.st_dev, actual.st_ino) != (expected.st_dev, expected.st_ino) {
        return Err(SafeFsError::Raced(shown.to_owned()));
    }
    Ok(())
}

/// The caller must check that the result is the expected file.
fn open_by_name(
    dir: &OwnedFd,
    name: &OsStr,
    flags: OFlags,
    shown: &Path,
) -> Result<OwnedFd, SafeFsError> {
    // Do not block if the file has been replaced by a FIFO
    let safe_flags = flags | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let fd = match openat(dir, name, safe_flags, Mode::empty()) {
        Ok(fd) => fd,
        // Replaced by a symlink, or removed
        Err(Errno::LOOP | Errno::NOENT) => return Err(SafeFsError::Raced(shown.to_owned())),
        Err(e) => return Err(io_error(shown)(e)),
    };
    // Remove `O_NONBLOCK`
    fcntl_setfl(&fd, OFlags::empty()).map_err(io_error(shown))?;
    Ok(fd)
}

/// Create a file, and fail with `EEXIST` if there is already anything at `name`.
fn create_exclusive(
    dir: &OwnedFd,
    name: &OsStr,
    access: OFlags,
    mode: u32,
) -> Result<OwnedFd, Errno> {
    let flags = access
        | OFlags::CREATE
        | OFlags::EXCL
        | OFlags::NOFOLLOW
        | OFlags::CLOEXEC
        | OFlags::NOCTTY;
    openat(dir, name, flags, Mode::from_raw_mode(mode))
}

fn create_file(
    dir: &OwnedFd,
    name: &OsStr,
    shown: &Path,
    opts: &SafeOpenOptions,
    euid: u32,
) -> Result<OwnedFd, SafeFsError> {
    let fd = match create_exclusive(dir, name, opts.access_flags(), opts.mode) {
        Ok(fd) => fd,
        Err(Errno::EXIST) => return Err(SafeFsError::Raced(shown.to_owned())),
        Err(e) => return Err(io_error(shown)(e)),
    };
    if opts.policy == TrustPolicy::Strict {
        check_strict(&fstat_at_path(&fd, shown)?, shown, euid)?;
    }
    Ok(fd)
}

/// Resolve `path`, and return a descriptor of the open file, or an `O_PATH` descriptor of the
/// directory.
///
/// `euid` is the identity used for trust decisions. It is always the effective UID, except in
/// tests, where it allows testing files owned by another user without being root.
fn walk(
    path: &Path,
    opts: &SafeOpenOptions,
    target: WalkTarget,
    euid: u32,
) -> Result<OwnedFd, SafeFsError> {
    if path.as_os_str().is_empty() {
        return Err(SafeFsError::PathHasNoFilename(path.to_owned()));
    }

    let mut pending = VecDeque::new();
    for comp in path.components() {
        match comp {
            Component::Normal(name) => pending.push_back(Step::Name(name.to_owned())),
            Component::CurDir | Component::RootDir => {}
            Component::ParentDir if opts.policy == TrustPolicy::CfengineCompatible => {
                pending.push_back(Step::Parent)
            }
            // Our own paths do not need `..`, so this is probably a path traversal
            Component::ParentDir | Component::Prefix(_) => {
                return Err(SafeFsError::InvalidPathComponent(path.to_owned()));
            }
        }
    }

    if target == WalkTarget::File {
        if pending.is_empty() {
            return Err(SafeFsError::PathHasNoFilename(path.to_owned()));
        }
        if requires_directory(path) {
            return Err(SafeFsError::InvalidPathComponent(path.to_owned()));
        }
    }

    let start = if path.has_root() { "/" } else { "." };
    let mut cur = open_start(start, opts, euid)?;
    let mut shown = PathBuf::from(start);
    let mut links = 0;
    let mut create_attempts = 0;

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

        let fd = match open_component(&cur, &name, want_file) {
            Ok(fd) => fd,
            Err(Errno::NOENT) if want_file && opts.create => {
                check_pending_links(&pending, (euid, getegid().as_raw()))?;
                create_attempts += 1;
                match create_file(&cur, &name, &shown, opts, euid) {
                    // Probably created by a concurrent process, start again with the new file
                    Err(SafeFsError::Raced(_)) if create_attempts < MAX_CREATE_ATTEMPTS => {
                        shown.pop();
                        pending.push_front(Step::Name(name));
                        continue;
                    }
                    result => return result,
                }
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
                check_shared_dir_entry(&fstat_at_path(&cur, &shown)?, &st, &shown, euid)?;
                if is_procfs(&cur).map_err(io_error(&shown))? {
                    return Err(SafeFsError::ProcfsSymlink(shown));
                }
                links += 1;
                if links > MAX_SYMLINKS {
                    return Err(SafeFsError::TooManySymlinks(path.to_owned()));
                }
                let link_target = readlinkat(&fd, "", Vec::new()).map_err(io_error(&shown))?;
                let link_target = PathBuf::from(OsString::from_vec(link_target.into_bytes()));
                if want_file && requires_directory(&link_target) {
                    return Err(SafeFsError::NotFile(shown));
                }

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
                if opts.write || opts.create {
                    check_shared_dir_entry(&fstat_at_path(&cur, &shown)?, &st, &shown, euid)?;
                }
                check_pending_links(&pending, ids(&st))?;
                return reopen_file(&fd, &cur, &name, &shown, opts);
            }
            _ if want_file => return Err(SafeFsError::NotFile(shown)),
            _ => return Err(SafeFsError::NotDirectory(shown)),
        }
    }

    match target {
        WalkTarget::Dir => Ok(cur),
        WalkTarget::File => Err(SafeFsError::NotFile(path.to_owned())),
    }
}

/// An open directory, to work on its entries without resolving its path again.
///
/// The path is checked once, when opening the directory. All operations then apply to this
/// directory, even if its path has since been replaced by something else.
///
/// Entries are designated by their name, which cannot contain `/` or be `..`. The operations never
/// follow symlinks.
///
/// # Example
///
/// Replace a file atomically:
///
/// ```
/// use std::io::Write;
/// use rudder_commons::fs::safefs::{SafeDir, TrustPolicy};
///
/// # use std::os::unix::fs::PermissionsExt;
/// # let tmp = tempfile::tempdir()?;
/// # std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700))?;
/// let dir = SafeDir::open(tmp.path(), TrustPolicy::Strict)?;
/// // Use an unpredictable name if other users can write to the directory
/// let mut file = dir.create_new("state.json.tmp", 0o600)?;
/// file.write_all(b"{}")?;
/// file.sync_all()?;
/// dir.rename(&file, "state.json.tmp", "state.json")?;
/// dir.sync()?;
/// # assert_eq!(std::fs::read(tmp.path().join("state.json"))?, b"{}");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct SafeDir {
    /// Opened with `O_PATH`
    fd: OwnedFd,
    /// Only for error messages
    path: PathBuf,
    policy: TrustPolicy,
    euid: u32,
}

impl SafeDir {
    pub fn open<P: AsRef<Path>>(path: P, policy: TrustPolicy) -> Result<Self, SafeFsError> {
        Self::open_as(path.as_ref(), policy, geteuid().as_raw())
    }

    fn open_as(path: &Path, policy: TrustPolicy, euid: u32) -> Result<Self, SafeFsError> {
        let fd = walk(path, &SafeOpenOptions::new(policy), WalkTarget::Dir, euid)?;
        Ok(Self {
            fd,
            path: path.to_owned(),
            policy,
            euid,
        })
    }

    /// Open the directory containing `path`, and give the name of `path` in this directory.
    ///
    /// The entry itself is not checked, and may not exist.
    pub fn open_parent(path: &Path, policy: TrustPolicy) -> Result<(Self, &OsStr), SafeFsError> {
        // `Path::file_name` ignores them
        if requires_directory(path) {
            return Err(SafeFsError::InvalidPathComponent(path.to_owned()));
        }
        let (Some(name), Some(parent)) = (path.file_name(), path.parent()) else {
            return Err(SafeFsError::PathHasNoFilename(path.to_owned()));
        };
        // The parent of a bare file name is empty
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        Ok((Self::open(parent, policy)?, name))
    }

    /// Create a file, open for reading and writing.
    ///
    /// Fails with [`ErrorKind::AlreadyExists`](std::io::ErrorKind::AlreadyExists) if there is
    /// already an entry with this name, including a dangling symlink.
    ///
    /// Only the permission bits of `mode` are used, and they are restricted by the umask.
    pub fn create_new<N: AsRef<OsStr>>(&self, name: N, mode: u32) -> Result<File, SafeFsError> {
        let (name, path) = self.entry(name.as_ref())?;
        let mode = mode & 0o777;
        check_create_mode(self.policy, mode)?;
        create_exclusive(&self.fd, name, OFlags::RDWR, mode)
            .map(File::from)
            .map_err(io_error(&path))
    }

    /// Rename `file`, whose current name is `from`, atomically replacing `to` if it exists.
    ///
    /// `file` is usually the result of [`create_new`](Self::create_new). With
    /// [`TrustPolicy::Strict`], it must be accepted by the policy.
    ///
    /// If `to` is a symlink, it is replaced, and its target is left untouched.
    ///
    /// Fails with [`SafeFsError::Raced`] if `from` or `to` is not `file`, before or after the rename.
    /// Users who can rename the entries of the directory, like its owner, can replace `from` at the
    /// last moment. They could as well replace `to` later, but this ensures that success means that
    /// `file` has been put in place. If this is detected after the rename, `to` has already been
    /// replaced.
    pub fn rename<F: AsRef<OsStr>, T: AsRef<OsStr>>(
        &self,
        file: &File,
        from: F,
        to: T,
    ) -> Result<(), SafeFsError> {
        let (from, from_path) = self.entry(from.as_ref())?;
        let (to, to_path) = self.entry(to.as_ref())?;
        let expected = fstat_at_path(file, &from_path)?;
        if self.policy == TrustPolicy::Strict {
            check_strict(&expected, &from_path, self.euid)?;
        }
        self.check_entry(from, &expected, &from_path)?;
        self.rename_and_check(&expected, (from, &from_path), (to, &to_path))
    }

    /// `from` can have been replaced since it was checked, so check what has been renamed.
    fn rename_and_check(
        &self,
        expected: &Stat,
        (from, from_path): (&OsStr, &Path),
        (to, to_path): (&OsStr, &Path),
    ) -> Result<(), SafeFsError> {
        renameat(&self.fd, from, &self.fd, to).map_err(io_error(from_path))?;
        self.check_entry(to, expected, to_path)
    }

    /// Check that `name` is the `expected` file.
    fn check_entry(&self, name: &OsStr, expected: &Stat, path: &Path) -> Result<(), SafeFsError> {
        match statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(actual) => check_same_file(expected, &actual, path),
            Err(Errno::NOENT) => Err(SafeFsError::Raced(path.to_owned())),
            Err(e) => Err(io_error(path)(e)),
        }
    }

    /// Remove a file or a symlink.
    pub fn remove_file<N: AsRef<OsStr>>(&self, name: N) -> Result<(), SafeFsError> {
        let (name, path) = self.entry(name.as_ref())?;
        unlinkat(&self.fd, name, AtFlags::empty()).map_err(io_error(&path))
    }

    /// Flush the directory to disk, for example to make a [`rename`](Self::rename) durable.
    pub fn sync(&self) -> Result<(), SafeFsError> {
        // `O_PATH` descriptors do not support `fsync`
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        openat(&self.fd, ".", flags, Mode::empty())
            .and_then(fsync)
            .map_err(io_error(&self.path))
    }

    /// Check that `name` is an entry of this directory, and give its path for error messages.
    fn entry<'a>(&self, name: &'a OsStr) -> Result<(&'a OsStr, PathBuf), SafeFsError> {
        let path = self.path.join(name);
        match name.as_bytes() {
            b"" | b"." | b".." => Err(SafeFsError::InvalidPathComponent(path)),
            bytes if bytes.contains(&b'/') => Err(SafeFsError::InvalidPathComponent(path)),
            _ => Ok((name, path)),
        }
    }
}

/// Change the current working directory.
///
/// This affects the whole process, including the other threads.
///
/// # Example
///
/// ```
/// use std::fs::Permissions;
/// use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
/// use rudder_commons::fs::safefs::{safe_chdir, TrustPolicy};
///
/// # let dir = tempfile::tempdir()?;
/// # std::fs::set_permissions(dir.path(), Permissions::from_mode(0o700))?;
/// # std::fs::DirBuilder::new().mode(0o700).create(dir.path().join("work"))?;
/// safe_chdir(dir.path().join("work"), TrustPolicy::Strict)?;
/// assert_eq!(
///     std::env::current_dir()?,
///     dir.path().join("work").canonicalize()?
/// );
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn safe_chdir<P: AsRef<Path>>(path: P, policy: TrustPolicy) -> Result<(), SafeFsError> {
    let dir = SafeDir::open(path, policy)?;
    fchdir(&dir.fd).map_err(io_error(&dir.path))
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
    fn strict_rejects_parent_dir_component() {
        let tmp = tmp();
        create_dir(&tmp, "dir", 0o700);
        create_file(&tmp, "file", 0o600);
        let err = strict().open(tmp.path().join("dir/../file")).unwrap_err();
        assert!(matches!(err, SafeFsError::InvalidPathComponent(_)));
    }

    #[test]
    fn resolves_parent_dir_components_like_the_kernel() {
        let tmp = tmp();
        create_dir(&tmp, "other", 0o700);
        create_dir(&tmp, "other/dir", 0o700);
        create_link(&tmp, "link", "other/dir");
        // Where we would go by only removing the last component of the path
        fs::write(tmp.path().join("file"), "wrong").unwrap();
        create_file(&tmp, "other/file", 0o600);

        for name in ["link/../file", "other/dir/../file", "link/../../other/file"] {
            let path = tmp.path().join(name);
            assert_eq!(fs::read(&path).unwrap(), b"data", "{name}");
            assert_eq!(content(compatible().open(&path).unwrap()), "data", "{name}");
        }
        // The parent of the root is the root
        compatible().open("/../etc/passwd").unwrap();

        for name in [
            "missing/../file",
            "file/../file",
            "other/dir/..",
            "other/..",
        ] {
            let path = tmp.path().join(name);
            fs::read(&path).unwrap_err();
            compatible().open(&path).unwrap_err();
            compatible()
                .write(true)
                .create(true)
                .open(&path)
                .unwrap_err();
        }
    }

    #[test]
    fn parent_dir_component_does_not_bypass_the_symlink_check() {
        let tmp = tmp();
        // Owned by root
        let link = create_link(&tmp, "link", "/etc");
        untrust(&link);
        let err = compatible()
            .open_as(&link.join("../etc/passwd"), other_user())
            .unwrap_err();
        assert!(
            matches!(err, SafeFsError::SymLinkOwnerMismatch { .. }),
            "{err}"
        );
    }

    // The nominal case of `safe_chdir` is tested by its example, which runs in its own process: changing
    // the current directory here would break the other tests using relative paths.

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

    /// A new entry of `/tmp`, which belongs to root and not to `other_user`.
    fn in_tmp<T>(create: impl FnMut(&Path) -> std::io::Result<T>) -> tempfile::NamedTempFile<T> {
        let entry = tempfile::Builder::new().make_in("/tmp", create).unwrap();
        untrust(entry.path());
        entry
    }

    #[test]
    fn does_not_write_to_files_planted_in_shared_directory() {
        let planted = in_tmp(|path| fs::write(path, "planted"));
        for opts in [
            compatible().write(true).truncate(true),
            compatible().write(true).truncate(true).create(true),
            compatible().create(true),
        ] {
            let err = opts.open_as(planted.path(), other_user()).unwrap_err();
            assert!(
                matches!(err, SafeFsError::UntrustedInSharedDirectory { .. }),
                "{err}"
            );
        }
        let file = compatible().open_as(planted.path(), other_user()).unwrap();
        assert_eq!(content(file), "planted");
    }

    #[test]
    fn does_not_follow_symlinks_planted_in_shared_directory() {
        let tmp = tmp();
        let file = create_file(&tmp, "file", 0o644);
        untrust(&file);
        let link = in_tmp(|path| symlink(&file, path));
        let err = compatible().open_as(link.path(), other_user()).unwrap_err();
        assert!(
            matches!(err, SafeFsError::UntrustedInSharedDirectory { .. }),
            "{err}"
        );
    }

    #[test]
    fn accepts_files_of_the_shared_directory_owner() {
        let tmp = tmp();
        let dir = create_dir(&tmp, "dir", 0o1777);
        let file = create_file(&tmp, "dir/file", 0o644);
        let link = create_link(&tmp, "dir/link", "file");
        for path in [&dir, &file, &link] {
            untrust(path);
        }
        for path in [&file, &link] {
            compatible()
                .write(true)
                .open_as(path, other_user())
                .unwrap();
        }
    }

    #[test]
    fn rejects_hard_links_in_shared_directory() {
        let tmp = tmp();
        create_dir(&tmp, "shared", 0o1777);
        let file = create_file(&tmp, "file", 0o600);
        let link = create_link(&tmp, "link", &file);
        let hard_file = tmp.path().join("shared/file");
        fs::hard_link(&file, &hard_file).unwrap();
        // This does not follow the symlink
        let hard_link = tmp.path().join("shared/link");
        fs::hard_link(&link, &hard_link).unwrap();

        for path in [&hard_file, &hard_link] {
            let err = compatible().write(true).open(path).unwrap_err();
            assert!(matches!(err, SafeFsError::HardLinked { .. }), "{err}");
        }
        // Still allowed out of shared directories
        compatible().write(true).open(&link).unwrap();
    }

    #[test]
    fn strict_rejects_hard_linked_symlink_in_shared_directory() {
        let tmp = tmp();
        create_dir(&tmp, "shared", 0o1777);
        create_file(&tmp, "file", 0o600);
        let link = create_link(&tmp, "link", tmp.path().join("file"));
        let hard_link = tmp.path().join("shared/link");
        fs::hard_link(&link, &hard_link).unwrap();
        let err = strict().open(&hard_link).unwrap_err();
        assert!(matches!(err, SafeFsError::HardLinked { .. }), "{err}");
    }

    #[test]
    fn strict_does_not_create_writable_file() {
        let tmp = tmp();
        let path = tmp.path().join("new");
        let err = strict()
            .write(true)
            .create(true)
            .mode(0o660)
            .open(&path)
            .unwrap_err();
        assert!(matches!(err, SafeFsError::InvalidOptions(_)));
        assert!(!path.exists());
    }

    #[test]
    fn does_not_open_a_file_as_a_directory() {
        let tmp = tmp();
        let file = create_file(&tmp, "file", 0o600);
        create_dir(&tmp, "dir", 0o700);
        create_file(&tmp, "dir/file", 0o600);
        let mut opts = compatible();
        opts.write(true).truncate(true).create(true);

        for name in ["file/", "file/.", "file/./"] {
            let err = opts.open(tmp.path().join(name)).unwrap_err();
            assert!(matches!(err, SafeFsError::InvalidPathComponent(_)));
        }
        for (name, target) in [("slash", "file/"), ("dot", "file/."), ("new", "missing/")] {
            let link = create_link(&tmp, name, target);
            let err = opts.open(link).unwrap_err();
            assert!(matches!(err, SafeFsError::NotFile(_)));
        }
        assert_eq!(fs::read(file).unwrap(), b"data");
        assert!(!tmp.path().join("missing").exists());

        // Valid when the target is used as a directory
        let link = create_link(&tmp, "to_dir", "dir/");
        opts.open(link.join("file")).unwrap();
    }

    #[test]
    fn does_not_follow_procfs_symlinks() {
        for path in ["/proc/self/status", "/proc/self/root/etc/passwd"] {
            let err = compatible().open(path).unwrap_err();
            assert!(matches!(err, SafeFsError::ProcfsSymlink(_)), "{err}");
        }
        compatible().open("/proc/version").unwrap();
    }

    #[test]
    fn creates_a_file_concurrently() {
        let tmp = tmp();
        for i in 0..100 {
            let path = tmp.path().join(i.to_string());
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| compatible().write(true).create(true).open(&path).unwrap());
                }
            });
        }
    }

    #[test]
    fn opens_the_checked_file_after_a_replacement() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        let dir = OwnedFd::from(File::open(tmp.path()).unwrap());
        let name = OsStr::new("file");
        let checked = open_component(&dir, name, true).unwrap();

        fs::remove_file(&path).unwrap();
        symlink("/etc/passwd", &path).unwrap();

        let fd = reopen_file(&checked, &dir, name, &path, &compatible()).unwrap();
        assert_eq!(content(File::from(fd)), "data");
    }

    #[test]
    fn opens_by_name_without_procfs() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        let link = create_link(&tmp, "link", "file");
        let dir = OwnedFd::from(File::open(tmp.path()).unwrap());
        let open =
            |path: &Path| open_by_name(&dir, path.file_name().unwrap(), OFlags::RDONLY, path);

        let fd = open(&path).unwrap();
        let flags = rustix::fs::fcntl_getfl(&fd).unwrap();
        assert!(!flags.contains(OFlags::NONBLOCK));
        assert_eq!(content(File::from(fd)), "data");

        for replacement in [link, tmp.path().join("missing")] {
            assert!(matches!(open(&replacement), Err(SafeFsError::Raced(_))));
        }
    }

    #[test]
    fn detects_another_file() {
        let tmp = tmp();
        let file = File::open(create_file(&tmp, "file", 0o600)).unwrap();
        let other = File::open(create_file(&tmp, "other", 0o600)).unwrap();
        let path = Path::new("file");
        let (file, other) = (
            fstat_at_path(&file, path).unwrap(),
            fstat_at_path(&other, path).unwrap(),
        );
        check_same_file(&file, &file, path).unwrap();
        let err = check_same_file(&file, &other, path).unwrap_err();
        assert!(matches!(err, SafeFsError::Raced(_)));
    }

    #[test]
    fn chdir_rejects_empty_path() {
        let err = safe_chdir("", TrustPolicy::CfengineCompatible).unwrap_err();
        assert!(matches!(err, SafeFsError::PathHasNoFilename(_)));
    }

    #[test]
    fn directories_do_not_need_read_permission() {
        let tmp = tmp();
        let dir = create_dir(&tmp, "dir", 0o300);
        let result = SafeDir::open(&dir, TrustPolicy::CfengineCompatible);
        // Allow removing the directory
        fs::set_permissions(&dir, Permissions::from_mode(0o700)).unwrap();
        result.unwrap();
    }

    fn open_dir(path: &Path) -> SafeDir {
        SafeDir::open(path, TrustPolicy::CfengineCompatible).unwrap()
    }

    fn replace(dir: &SafeDir, name: &str) {
        let mut file = dir.create_new("new", 0o640).unwrap();
        file.write_all(b"new").unwrap();
        dir.rename(&file, "new", name).unwrap();
        dir.sync().unwrap();
    }

    #[test]
    fn dir_replaces_file() {
        let tmp = tmp();
        let path = create_file(&tmp, "file", 0o600);
        let dir = open_dir(tmp.path());
        replace(&dir, "file");
        assert_eq!(fs::read(&path).unwrap(), b"new");

        dir.remove_file("file").unwrap();
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[test]
    fn dir_replaces_symlink_and_not_its_target() {
        let tmp = tmp();
        let target = create_file(&tmp, "target", 0o600);
        let link = create_link(&tmp, "link", "target");
        let dir = open_dir(tmp.path());
        replace(&dir, "link");
        assert_eq!(fs::read(&link).unwrap(), b"new");
        assert_eq!(fs::read(&target).unwrap(), b"data");

        let link = create_link(&tmp, "other", "target");
        dir.remove_file("other").unwrap();
        assert!(!link.is_symlink());
        assert!(target.exists());
    }

    #[test]
    fn dir_is_not_affected_by_a_replacement_of_its_path() {
        let tmp = tmp();
        let path = create_dir(&tmp, "dir", 0o700);
        let moved = tmp.path().join("moved");
        let victim = create_dir(&tmp, "victim", 0o700);
        let victim_file = create_file(&tmp, "victim/file", 0o600);

        let dir = open_dir(&path);
        fs::rename(&path, &moved).unwrap();
        symlink(&victim, &path).unwrap();
        replace(&dir, "file");

        assert_eq!(fs::read(moved.join("file")).unwrap(), b"new");
        assert_eq!(fs::read(victim_file).unwrap(), b"data");
        assert_eq!(fs::read_dir(victim).unwrap().count(), 1);
    }

    #[test]
    fn dir_applies_the_trust_policy() {
        let tmp = tmp();
        // Owned by root
        let link = create_link(&tmp, "link", "/etc");
        untrust(&link);
        let err = SafeDir::open_as(&link, TrustPolicy::CfengineCompatible, other_user());
        assert!(matches!(
            err.unwrap_err(),
            SafeFsError::SymLinkOwnerMismatch { .. }
        ));

        let writable = create_dir(&tmp, "writable", 0o777);
        let err = SafeDir::open(&writable, TrustPolicy::Strict).unwrap_err();
        assert!(matches!(err, SafeFsError::WritableByOthers { .. }));

        let file = create_file(&tmp, "file", 0o600);
        let err = SafeDir::open(&file, TrustPolicy::Strict).unwrap_err();
        assert!(matches!(err, SafeFsError::NotDirectory(_)));
    }

    #[test]
    fn dir_does_not_create_over_an_existing_entry() {
        let tmp = tmp();
        let file = create_file(&tmp, "file", 0o600);
        create_link(&tmp, "link", "file");
        create_link(&tmp, "dangling", "missing");
        let dir = open_dir(tmp.path());
        for name in ["file", "link", "dangling"] {
            let err = dir.create_new(name, 0o600).unwrap_err();
            assert!(matches!(
                err,
                SafeFsError::Io { path, error }
                    if path == tmp.path().join(name) && error.kind() == ErrorKind::AlreadyExists
            ));
        }
        assert_eq!(fs::read(file).unwrap(), b"data");
        assert!(!tmp.path().join("missing").exists());
    }

    #[test]
    fn dir_creates_files_with_mode() {
        let tmp = tmp();
        let dir = SafeDir::open(tmp.path(), TrustPolicy::Strict).unwrap();
        let file = dir.create_new("file", 0o4600).unwrap();
        assert_eq!(file.metadata().unwrap().mode() & 0o7777, 0o600);

        let err = dir.create_new("writable", 0o620).unwrap_err();
        assert!(matches!(err, SafeFsError::InvalidOptions(_)));
        assert!(!tmp.path().join("writable").exists());
    }

    #[test]
    fn dir_only_accepts_names() {
        let tmp = tmp();
        create_file(&tmp, "file", 0o600);
        create_dir(&tmp, "dir", 0o700);
        create_file(&tmp, "dir/file", 0o600);
        let dir = open_dir(tmp.path());
        let file = File::open(tmp.path().join("file")).unwrap();
        for name in ["", ".", "..", "/file", "dir/file", "../file", "file/"] {
            for result in [
                dir.create_new(name, 0o600).map(|_| ()),
                dir.rename(&file, name, "to"),
                dir.rename(&file, "file", name),
                dir.remove_file(name),
            ] {
                let err = result.unwrap_err();
                assert!(
                    matches!(err, SafeFsError::InvalidPathComponent(_)),
                    "{name}: {err}"
                );
            }
        }
    }

    #[test]
    fn dir_only_renames_the_given_file() {
        let tmp = tmp();
        let dst = create_file(&tmp, "dst", 0o600);
        let dir = open_dir(tmp.path());
        let file = dir.create_new("new", 0o600).unwrap();
        for replace in [
            |path: &Path| fs::write(path, "planted"),
            |path: &Path| symlink("/etc/passwd", path),
            |_: &Path| Ok(()),
        ] {
            let path = tmp.path().join("new");
            fs::remove_file(&path).ok();
            replace(&path).unwrap();
            let err = dir.rename(&file, "new", "dst").unwrap_err();
            assert!(matches!(err, SafeFsError::Raced(_)), "{err}");
        }
        assert_eq!(fs::read(dst).unwrap(), b"data");
    }

    #[test]
    fn dir_detects_a_replacement_after_the_first_check() {
        let tmp = tmp();
        let dir = open_dir(tmp.path());
        let file = dir.create_new("new", 0o600).unwrap();
        let expected = fstat_at_path(&file, Path::new("new")).unwrap();
        let (from, to) = (tmp.path().join("new"), tmp.path().join("dst"));
        let rename = || {
            dir.rename_and_check(
                &expected,
                (OsStr::new("new"), &from),
                (OsStr::new("dst"), &to),
            )
        };

        rename().unwrap();
        assert_eq!(fs::metadata(&to).unwrap().ino(), expected.st_ino);

        // `file` is now `dst`, and another file has the name of the source
        fs::write(&from, "planted").unwrap();
        let err = rename().unwrap_err();
        assert!(
            matches!(&err, SafeFsError::Raced(path) if *path == to),
            "{err}"
        );
        // The other file was really renamed
        assert_eq!(fs::read(&to).unwrap(), b"planted");
        assert!(!from.exists());
    }

    /// Supplements the previous test with real concurrency.
    #[test]
    fn dir_detects_a_replacement_during_rename() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let tmp = tmp();
        let path = |name: &str| tmp.path().join(name);
        let dir = open_dir(tmp.path());
        let file = dir.create_new("original", 0o600).unwrap();
        let inode = file.metadata().unwrap().ino();
        let done = AtomicBool::new(false);
        let mut successes = 0;
        // Number of times the destination was not the file after a success
        let mut wrong = 0;
        std::thread::scope(|s| {
            // Alternate between the file and another one
            s.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    fs::hard_link(path("original"), path("a")).unwrap();
                    fs::rename(path("a"), path("new")).unwrap();
                    fs::write(path("b"), "planted").unwrap();
                    fs::rename(path("b"), path("new")).unwrap();
                    // Does nothing when both are the same file
                    fs::remove_file(path("a")).ok();
                }
            });
            for _ in 0..20_000 {
                if dir.rename(&file, "new", "dst").is_ok() {
                    successes += 1;
                    if fs::metadata(path("dst")).unwrap().ino() != inode {
                        wrong += 1;
                    }
                }
            }
            done.store(true, Ordering::Relaxed);
        });
        // Otherwise nothing was tested
        assert_ne!(successes, 0);
        assert_eq!(wrong, 0, "out of {successes} successes");
    }

    #[test]
    fn dir_strict_does_not_rename_untrusted_file() {
        let planted = in_tmp(|path| fs::write(path, "planted"));
        let name = planted.path().file_name().unwrap();
        let file = File::open(planted.path()).unwrap();
        let dir = SafeDir::open_as(Path::new("/tmp"), TrustPolicy::Strict, other_user()).unwrap();
        let err = dir
            .rename(&file, name, "safefs_test_never_created")
            .unwrap_err();
        assert!(matches!(err, SafeFsError::NotOwned { .. }), "{err}");
        assert!(planted.path().exists());
    }

    #[test]
    fn dir_opens_parent() {
        let tmp = tmp();
        let open = |path: &Path| {
            SafeDir::open_parent(path, TrustPolicy::CfengineCompatible)
                .map(|(dir, name)| (dir.path, name.to_owned()))
        };

        let (dir, name) = open(&tmp.path().join("file")).unwrap();
        assert_eq!(
            (dir.as_path(), name.as_os_str()),
            (tmp.path(), "file".as_ref())
        );
        let (dir, name) = open(Path::new("file")).unwrap();
        assert_eq!(
            (dir.as_path(), name.as_os_str()),
            (Path::new("."), "file".as_ref())
        );

        for path in [
            "",
            ".",
            "..",
            "/",
            "/tmp/",
            "/tmp/file/",
            "/tmp/file/.",
            "/tmp/..",
        ] {
            open(Path::new(path)).unwrap_err();
        }
    }
}
