// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Windows permissions: owner and DACL.
//!
//! Trusted accounts are SYSTEM, the Administrators group and the current user: the
//! agent runs as one of them. Files are created with a protected DACL (nothing
//! inherited from the directory) that grants them full control, and read access to
//! Everyone for a public file.

use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};

use anyhow::{Result, bail};
use windows::{
    Win32::{
        Foundation::{GENERIC_ALL, GENERIC_WRITE, HANDLE, HLOCAL, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
                SDDL_REVISION_1, SE_FILE_OBJECT,
            },
            CreateWellKnownSid, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation,
            GetTokenInformation, INHERIT_ONLY_ACE, OWNER_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
            TOKEN_USER, TokenUser, WELL_KNOWN_SID_TYPE, WinBuiltinAdministratorsSid,
            WinLocalSystemSid,
        },
        Storage::FileSystem::{
            CREATE_NEW, CreateFileW, DELETE, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_NONE, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA,
            FILE_WRITE_EA, WRITE_DAC, WRITE_OWNER,
        },
        System::{
            SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use super::Visibility;

/// Rights that let an account change the file, or its owner or DACL.
const WRITE_RIGHTS: u32 = FILE_WRITE_DATA.0
    | FILE_APPEND_DATA.0
    | FILE_WRITE_EA.0
    | FILE_WRITE_ATTRIBUTES.0
    | DELETE.0
    | WRITE_DAC.0
    | WRITE_OWNER.0
    | GENERIC_WRITE.0
    | GENERIC_ALL.0;

/// What `check` treats as granting everything: a NULL DACL, or an ACE whose effect is
/// not computed here.
const ALL_RIGHTS: u32 = u32::MAX;

/// Full control for SYSTEM and Administrators, inheritance blocked (`P`).
const PRIVATE_SDDL: PCWSTR = w!("D:P(A;;FA;;;SY)(A;;FA;;;BA)");
/// The same, and read access for Everyone, as mode `0644`.
const PUBLIC_SDDL: PCWSTR = w!("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;WD)");

/// Who could read or replace a file.
pub(super) struct FileAccess {
    owner_trusted: bool,
    /// Rights granted to accounts other than the trusted ones.
    others: u32,
}

impl FileAccess {
    pub(super) fn check(&self, visibility: Visibility) -> Result<()> {
        if !self.owner_trusted {
            bail!("owned by an account other than SYSTEM, Administrators or the current user");
        }
        let (forbidden, expected) = match visibility {
            Visibility::Private => (ALL_RIGHTS, "no access"),
            Visibility::Public => (WRITE_RIGHTS, "no write access"),
        };
        if self.others & forbidden != 0 {
            bail!(
                "its DACL grants rights {:#010x} to accounts other than SYSTEM, \
                 Administrators and the current user, expected {expected} for them",
                self.others
            );
        }
        Ok(())
    }
}

pub(super) fn open_read(path: &Path) -> Result<(File, FileAccess)> {
    // Opens a symlink itself rather than its target, so it fails the regular file check.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    if !file.metadata()?.file_type().is_file() {
        bail!("not a regular file");
    }
    let access = file_access(&file)?;
    Ok((file, access))
}

pub(super) fn create_new(path: &Path, visibility: Visibility) -> Result<File> {
    let sddl = match visibility {
        Visibility::Private => PRIVATE_SDDL,
        Visibility::Public => PUBLIC_SDDL,
    };
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `sddl` is a NUL-terminated wide string literal; on success the descriptor
    // is allocated by the system and freed by the guard.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
    }
    let _descriptor = LocalGuard(descriptor.0);
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // CREATE_NEW fails if anything, a symlink included, exists at the path.
    // SAFETY: the path and the attributes outlive the call; the returned handle is owned
    // by the `File` from here on.
    unsafe {
        let handle = CreateFileW(
            &HSTRING::from(path),
            GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            Some(&attributes),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )?;
        Ok(File::from_raw_handle(handle.0))
    }
}

/// Windows has no directory sync: `MoveFileEx`, behind `fs::rename`, is durable enough
/// once it returns.
pub(super) fn sync_parent(_path: &Path) -> Result<()> {
    Ok(())
}

fn file_access(file: &File) -> Result<FileAccess> {
    let trusted = TrustedAccounts::new()?;
    let mut owner = PSID::default();
    let mut dacl: *mut ACL = ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle is open with READ_CONTROL (`read(true)` asks GENERIC_READ). The
    // owner and DACL point into the descriptor, which the guard frees after their last
    // use below.
    unsafe {
        GetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            Some(&mut dacl),
            None,
            Some(&mut descriptor),
        )
        .ok()?;
    }
    let _descriptor = LocalGuard(descriptor.0);
    let owner_trusted = trusted.contains(owner);
    // A NULL DACL grants everything to everyone.
    let others = if dacl.is_null() {
        ALL_RIGHTS
    } else {
        // SAFETY: `dacl` is non-null and points into the live descriptor.
        unsafe { rights_of_others(dacl, &trusted)? }
    };
    Ok(FileAccess {
        owner_trusted,
        others,
    })
}

/// Union of the rights the allow ACEs give to untrusted accounts. Deny ACEs are ignored:
/// they can only narrow access, so ignoring them overestimates it, which fails closed.
///
/// # Safety
///
/// `dacl` must point to a valid ACL.
unsafe fn rights_of_others(dacl: *const ACL, trusted: &TrustedAccounts) -> Result<u32> {
    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: `size` is the structure `AclSizeInformation` fills, with its exact size.
    unsafe {
        GetAclInformation(
            dacl,
            (&raw mut size).cast(),
            size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )?;
    }
    let mut others = 0;
    for index in 0..size.AceCount {
        let mut ace: *mut c_void = ptr::null_mut();
        // SAFETY: `index` is below the ACE count; every ACE starts with an `ACE_HEADER`,
        // and an ACCESS_ALLOWED ACE is an `ACCESS_ALLOWED_ACE` whose SID starts at
        // `SidStart`.
        unsafe {
            GetAce(dacl, index, &mut ace)?;
            let header = &*ace.cast::<ACE_HEADER>();
            if u32::from(header.AceFlags) & INHERIT_ONLY_ACE.0 != 0 {
                // Applies to children only, not to this file.
                continue;
            }
            match u32::from(header.AceType) {
                ACCESS_DENIED_ACE_TYPE => {}
                ACCESS_ALLOWED_ACE_TYPE => {
                    let allowed = &*ace.cast::<ACCESS_ALLOWED_ACE>();
                    let sid = PSID((&raw const allowed.SidStart).cast_mut().cast());
                    if !trusted.contains(sid) {
                        others |= allowed.Mask;
                    }
                }
                // Object, callback or conditional ACEs: not expected on a key file, and
                // their effect is not computed here.
                _ => others = ALL_RIGHTS,
            }
        }
    }
    Ok(others)
}

/// SYSTEM, Administrators and the user of the current process.
struct TrustedAccounts {
    system: Sid,
    administrators: Sid,
    /// A `TOKEN_USER` followed by the SID it points to. `u64` keeps it aligned.
    token_user: Vec<u64>,
}

/// A well-known SID. `u32` keeps it aligned like a `SID`.
struct Sid([u32; SECURITY_MAX_SID_SIZE as usize / 4]);

impl Sid {
    fn well_known(kind: WELL_KNOWN_SID_TYPE) -> Result<Self> {
        let mut sid = Self([0; SECURITY_MAX_SID_SIZE as usize / 4]);
        let mut size = SECURITY_MAX_SID_SIZE;
        // SAFETY: the buffer holds `size` bytes, the largest SID there is.
        unsafe {
            CreateWellKnownSid(kind, None, Some(sid.as_psid()), &mut size)?;
        }
        Ok(sid)
    }

    fn as_psid(&mut self) -> PSID {
        PSID(self.0.as_mut_ptr().cast())
    }
}

impl TrustedAccounts {
    fn new() -> Result<Self> {
        Ok(Self {
            system: Sid::well_known(WinLocalSystemSid)?,
            administrators: Sid::well_known(WinBuiltinAdministratorsSid)?,
            token_user: current_token_user()?,
        })
    }

    fn contains(&self, sid: PSID) -> bool {
        // SAFETY: the token user buffer starts with the `TOKEN_USER` the system wrote.
        let user = unsafe { (*self.token_user.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        let system = PSID(self.system.0.as_ptr().cast_mut().cast());
        let administrators = PSID(self.administrators.0.as_ptr().cast_mut().cast());
        // SAFETY: every SID here is valid: from the system, or built by it.
        [system, administrators, user]
            .into_iter()
            .any(|trusted| unsafe { EqualSid(sid, trusted).is_ok() })
    }
}

fn current_token_user() -> Result<Vec<u64>> {
    let mut token = HANDLE::default();
    // SAFETY: the pseudo-handle of the current process needs no closing; the token
    // handle is owned, and closed, by `OwnedHandle`.
    let token = unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        OwnedHandle::from_raw_handle(token.0)
    };
    let token = HANDLE(token.as_raw_handle());
    let mut needed = 0u32;
    // SAFETY: a first call with no buffer only reports the size needed, and fails for
    // that reason, which is expected.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
    let mut buffer = vec![0u64; (needed as usize).div_ceil(8)];
    // SAFETY: the buffer holds at least `needed` bytes.
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            needed,
            &mut needed,
        )?;
    }
    Ok(buffer)
}

/// Frees memory the system allocated with `LocalAlloc`.
struct LocalGuard(*mut c_void);

impl Drop for LocalGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from the system, which allocated it with
            // `LocalAlloc`, and is freed once.
            unsafe {
                LocalFree(Some(HLOCAL(self.0)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{ReadFile, create, replace},
        *,
    };

    fn check(owner_trusted: bool, others: u32, visibility: Visibility) -> Result<()> {
        FileAccess {
            owner_trusted,
            others,
        }
        .check(visibility)
    }

    #[test]
    fn private_files_grant_nothing_to_others() {
        check(true, 0, Visibility::Private).unwrap();
        // FILE_READ_DATA, or a NULL DACL.
        assert!(check(true, 1, Visibility::Private).is_err());
        assert!(check(true, ALL_RIGHTS, Visibility::Private).is_err());
        assert!(check(false, 0, Visibility::Private).is_err());
    }

    #[test]
    fn public_files_grant_no_write_to_others() {
        // FILE_GENERIC_READ
        check(true, 0x0012_0089, Visibility::Public).unwrap();
        for right in [FILE_WRITE_DATA.0, DELETE.0, WRITE_DAC.0, GENERIC_ALL.0] {
            assert!(
                check(true, right, Visibility::Public).is_err(),
                "{right:#x}"
            );
        }
    }

    // Reading back a created file needs an elevated session (as on CI runners): the DACL
    // only grants access to SYSTEM and Administrators.
    #[test]
    fn created_files_pass_their_own_check() {
        let dir = tempfile::tempdir().unwrap();
        for visibility in [Visibility::Private, Visibility::Public] {
            let path = dir.path().join(format!("{visibility:?}"));
            create(&path, b"key", visibility).unwrap();
            let file = ReadFile::read(&path).unwrap();
            assert_eq!(file.content(), b"key");
            file.check_access(visibility).unwrap();
        }
    }

    #[test]
    fn replace_sets_a_protected_dacl() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        // Inherits the DACL of the temporary directory, readable by its user.
        std::fs::write(&path, "old").unwrap();
        replace(&path, b"new", Visibility::Private).unwrap();
        ReadFile::read(&path)
            .unwrap()
            .check_access(Visibility::Private)
            .unwrap();
    }
}
