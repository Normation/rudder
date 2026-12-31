// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The agent's identity on disk: its private key, and the public key and certificate
//! derived from it. [`ensure`] creates and repairs them, as `check_and_fix_keys` does in
//! `rudder-agent/share/commands/agent-check`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use rudder_commons::fs::read_if_exists;

use crate::{
    certificate::{AgentCertificate, CertificateInfo, check_node_id},
    file,
    key::{
        PublicKeyHash,
        rsa::{RsaPrivateKey, RsaPublicKey},
    },
};

/// Where the identity is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityFiles {
    pub private_key: PathBuf,
    /// `None` where the agent keeps no public key file, as on Windows.
    pub public_key: Option<PathBuf>,
    pub certificate: PathBuf,
}

/// What [`ensure`] did, file by file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityReport {
    pub private_key: PrivateKeyOutcome,
    /// `None` when there is no public key path.
    pub public_key: Option<DerivedFileOutcome>,
    pub certificate: DerivedFileOutcome,
}

/// What [`ensure`] did to the private key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivateKeyOutcome {
    Kept,
    /// There was none: the node has a new identity, which the server must learn from
    /// the next inventory.
    Created,
    /// Others could read it, and may have copied it. Now only its owner can.
    PermissionsFixed,
}

/// What [`ensure`] did to a file derived from the private key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DerivedFileOutcome {
    Kept,
    Created,
    Replaced(ReplaceReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceReason {
    /// It could not be read, or others could have modified it. The message says why.
    Invalid(String),
    /// It was made for another key.
    KeyMismatch,
    /// The certificate was made for another node id.
    NodeIdMismatch,
}

/// Makes sure the agent has a private key, and that the public key and the certificate
/// match it and `node_id`, creating or replacing files as needed.
///
/// The private key is the node's identity, so it is only created when missing: one that
/// cannot be read, is encrypted, is too small or that others could have modified is an
/// error, never silently replaced. The public key and the certificate are derived from it,
/// so they are rebuilt whenever they are unreadable, do not match or could have been
/// modified by others. A replaced file is not backed up: the caller does it first if it
/// needs to, as `agent check` does for the certificate.
///
/// On nodes that may still have an encrypted private key, call
/// [`RsaPrivateKey::remove_legacy_passphrase`] first.
pub fn ensure(files: &IdentityFiles, node_id: &str) -> Result<IdentityReport> {
    // Before a key is created for a node that cannot have a certificate.
    check_node_id(node_id)?;
    let (key, private_key) = ensure_private_key(&files.private_key)?;
    let hash = key.info()?.public_key_hash;
    let public_key = files
        .public_key
        .as_deref()
        .map(|path| ensure_public_key(path, &key, &hash))
        .transpose()?;
    let certificate = ensure_certificate(&files.certificate, &key, &hash, node_id)?;
    Ok(IdentityReport {
        private_key,
        public_key,
        certificate,
    })
}

fn ensure_private_key(path: &Path) -> Result<(RsaPrivateKey, PrivateKeyOutcome)> {
    if !exists(path)? {
        let key = RsaPrivateKey::generate()?;
        key.write(path)?;
        return Ok((key, PrivateKeyOutcome::Created));
    }
    let outcome = if file::make_private(path)
        .with_context(|| format!("checking the permissions of '{}'", path.display()))?
    {
        PrivateKeyOutcome::PermissionsFixed
    } else {
        PrivateKeyOutcome::Kept
    };
    Ok((RsaPrivateKey::read(path)?, outcome))
}

fn ensure_public_key(
    path: &Path,
    key: &RsaPrivateKey,
    hash: &PublicKeyHash,
) -> Result<DerivedFileOutcome> {
    if !exists(path)? {
        key.public_key()?.write(path)?;
        return Ok(DerivedFileOutcome::Created);
    }
    let reason = match RsaPublicKey::read(path).and_then(|key| key.info()) {
        Ok(info) if info.public_key_hash == *hash => return Ok(DerivedFileOutcome::Kept),
        Ok(_) => ReplaceReason::KeyMismatch,
        Err(e) => ReplaceReason::Invalid(format!("{e:#}")),
    };
    refuse_private_key(path)?;
    key.public_key()?.write(path)?;
    Ok(DerivedFileOutcome::Replaced(reason))
}

fn ensure_certificate(
    path: &Path,
    key: &RsaPrivateKey,
    hash: &PublicKeyHash,
    node_id: &str,
) -> Result<DerivedFileOutcome> {
    if !exists(path)? {
        AgentCertificate::create(key, node_id)?.write(path)?;
        return Ok(DerivedFileOutcome::Created);
    }
    let reason = match CertificateInfo::read(path) {
        Ok(info) if info.public_key_hash != *hash => ReplaceReason::KeyMismatch,
        Ok(info) if info.subject_uid.as_deref() != Some(node_id) => ReplaceReason::NodeIdMismatch,
        Ok(_) => return Ok(DerivedFileOutcome::Kept),
        Err(e) => ReplaceReason::Invalid(format!("{e:#}")),
    };
    refuse_private_key(path)?;
    AgentCertificate::create(key, node_id)?.write(path)?;
    Ok(DerivedFileOutcome::Replaced(reason))
}

/// To call before replacing a file: a private key anywhere in it may be the only copy of
/// another key pair. Looked for in the raw content, as it may be unusable (encrypted, too
/// small) or come after what OpenSSL read.
fn refuse_private_key(path: &Path) -> Result<()> {
    const MARKER: &[u8] = b"PRIVATE KEY-----";
    // Not the strict policy, as the file may be replaced because it does not follow it.
    let content = read_if_exists(path)?.unwrap_or_default();
    if content.windows(MARKER.len()).any(|w| w == MARKER) {
        bail!("'{}' holds a private key: move it away", path.display());
    }
    Ok(())
}

fn exists(path: &Path) -> Result<bool> {
    path.try_exists()
        .with_context(|| format!("looking for '{}'", path.display()))
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::LazyLock};

    use openssl::{
        pkey::{PKey, Private},
        rsa::Rsa,
        symm::Cipher,
    };
    use pretty_assertions::assert_eq;
    use tempfile::TempDir;

    use super::*;
    use crate::{
        file::{tempdir, write_with_mode},
        key::rsa::{RsaKeyInfo, RsaKeySize},
    };

    const NODE: &str = "67e00959-ccda-430d-b6c2-ad1f3e89276a";

    /// 2048 bits: generating the agent's 4096-bit keys in every test is slow.
    static KEY: LazyLock<Rsa<Private>> = LazyLock::new(|| Rsa::generate(2048).unwrap());
    static OTHER_KEY: LazyLock<Rsa<Private>> = LazyLock::new(|| Rsa::generate(2048).unwrap());

    /// An empty directory, and the paths in it.
    fn empty() -> (TempDir, IdentityFiles) {
        let dir = tempdir();
        let files = IdentityFiles {
            private_key: dir.path().join("localhost.priv"),
            public_key: Some(dir.path().join("localhost.pub")),
            certificate: dir.path().join("agent.cert"),
        };
        (dir, files)
    }

    /// A directory holding `KEY` as private key, and nothing else.
    fn with_key() -> (TempDir, IdentityFiles) {
        let (dir, files) = empty();
        write_with_mode(&files.private_key, KEY.private_key_to_pem().unwrap(), 0o600);
        (dir, files)
    }

    fn private_key(rsa: &Rsa<Private>) -> RsaPrivateKey {
        RsaPrivateKey::from_pem(&rsa.private_key_to_pem().unwrap()).unwrap()
    }

    fn encrypted(rsa: &Rsa<Private>) -> Vec<u8> {
        rsa.private_key_to_pem_passphrase(Cipher::aes_256_cbc(), b"passphrase")
            .unwrap()
    }

    fn certificate_for(rsa: &Rsa<Private>, node_id: &str) -> Vec<u8> {
        AgentCertificate::create(&private_key(rsa), node_id)
            .unwrap()
            .to_pem()
            .unwrap()
    }

    fn stored_key(files: &IdentityFiles) -> RsaKeyInfo {
        RsaPrivateKey::read(&files.private_key)
            .unwrap()
            .info()
            .unwrap()
    }

    /// The three files hold one key pair, and the certificate names `NODE`. Read without
    /// `ensure`, which is under test.
    fn assert_aligned(files: &IdentityFiles) {
        let key = stored_key(files);
        assert_eq!(
            CertificateInfo::read(&files.certificate).unwrap(),
            CertificateInfo {
                subject_uid: Some(NODE.to_string()),
                public_key_hash: key.public_key_hash,
            }
        );
        assert_eq!(
            RsaPublicKey::read(files.public_key.as_ref().unwrap())
                .unwrap()
                .info()
                .unwrap(),
            key
        );
    }

    fn all_kept() -> IdentityReport {
        IdentityReport {
            private_key: PrivateKeyOutcome::Kept,
            public_key: Some(DerivedFileOutcome::Kept),
            certificate: DerivedFileOutcome::Kept,
        }
    }

    #[test]
    fn creates_everything_then_keeps_it() {
        let (_dir, files) = empty();
        assert_eq!(
            ensure(&files, NODE).unwrap(),
            IdentityReport {
                private_key: PrivateKeyOutcome::Created,
                public_key: Some(DerivedFileOutcome::Created),
                certificate: DerivedFileOutcome::Created,
            }
        );
        assert_eq!(stored_key(&files).size, RsaKeySize::DEFAULT);
        assert_aligned(&files);

        assert_eq!(ensure(&files, NODE).unwrap(), all_kept());
    }

    #[test]
    fn derives_missing_files_from_the_existing_key() {
        let (_dir, files) = with_key();
        assert_eq!(
            ensure(&files, NODE).unwrap(),
            IdentityReport {
                private_key: PrivateKeyOutcome::Kept,
                public_key: Some(DerivedFileOutcome::Created),
                certificate: DerivedFileOutcome::Created,
            }
        );
        assert_aligned(&files);
        assert_eq!(stored_key(&files), private_key(&KEY).info().unwrap());
    }

    #[test]
    fn never_replaces_a_private_key_it_cannot_use() {
        for pem in [
            b"not a key".to_vec(),
            Vec::new(),
            Rsa::generate(2047).unwrap().private_key_to_pem().unwrap(),
            KEY.public_key_to_pem_pkcs1().unwrap(),
            encrypted(&KEY),
        ] {
            let (_dir, files) = empty();
            write_with_mode(&files.private_key, &pem, 0o600);
            assert!(ensure(&files, NODE).is_err());
            assert_eq!(fs::read(&files.private_key).unwrap(), pem);
            // Nothing is derived from a key that was refused.
            assert!(!files.public_key.as_ref().unwrap().exists());
            assert!(!files.certificate.exists());
        }
    }

    #[test]
    fn replaces_public_keys_that_do_not_match() {
        let (_dir, files) = with_key();
        let public = files.public_key.as_ref().unwrap();
        write_with_mode(public, OTHER_KEY.public_key_to_pem_pkcs1().unwrap(), 0o644);
        assert_eq!(
            ensure(&files, NODE).unwrap().public_key,
            Some(DerivedFileOutcome::Replaced(ReplaceReason::KeyMismatch))
        );
        assert_aligned(&files);

        write_with_mode(public, "garbage", 0o644);
        assert!(matches!(
            ensure(&files, NODE).unwrap().public_key,
            Some(DerivedFileOutcome::Replaced(ReplaceReason::Invalid(_)))
        ));
        assert_aligned(&files);
    }

    #[test]
    fn keeps_a_public_key_in_another_format() {
        let (_dir, files) = with_key();
        let spki = PKey::from_rsa(KEY.clone())
            .unwrap()
            .public_key_to_pem()
            .unwrap();
        write_with_mode(files.public_key.as_ref().unwrap(), &spki, 0o644);
        write_with_mode(&files.certificate, certificate_for(&KEY, NODE), 0o644);
        assert_eq!(ensure(&files, NODE).unwrap(), all_kept());
    }

    #[test]
    fn never_replaces_a_file_holding_a_private_key() {
        let key = OTHER_KEY.private_key_to_pem().unwrap();
        let weak = Rsa::generate(2047).unwrap().private_key_to_pem().unwrap();
        let after_a_certificate = [certificate_for(&OTHER_KEY, NODE), key.clone()].concat();
        for pem in [&key, &weak, &encrypted(&OTHER_KEY), &after_a_certificate] {
            let (_dir, files) = with_key();
            for path in [files.public_key.as_ref().unwrap(), &files.certificate] {
                // The permissions of the file do not change the result.
                write_with_mode(path, pem, 0o666);
                let err = format!("{:#}", ensure(&files, NODE).unwrap_err());
                assert!(err.contains("holds a private key"), "{err}");
                assert_eq!(&fs::read(path).unwrap(), pem);
                fs::remove_file(path).unwrap();
            }
        }
    }

    #[test]
    fn replaces_certificates_that_do_not_match() {
        for (pem, expected) in [
            (
                certificate_for(&OTHER_KEY, NODE),
                ReplaceReason::KeyMismatch,
            ),
            (certificate_for(&KEY, "root"), ReplaceReason::NodeIdMismatch),
        ] {
            let (_dir, files) = with_key();
            write_with_mode(&files.certificate, &pem, 0o644);
            assert_eq!(
                ensure(&files, NODE).unwrap().certificate,
                DerivedFileOutcome::Replaced(expected)
            );
            assert_aligned(&files);
        }

        let (_dir, files) = with_key();
        write_with_mode(&files.certificate, "garbage", 0o644);
        assert!(matches!(
            ensure(&files, NODE).unwrap().certificate,
            DerivedFileOutcome::Replaced(ReplaceReason::Invalid(_))
        ));
        assert_aligned(&files);
    }

    #[cfg(unix)]
    #[test]
    fn fixes_a_private_key_others_can_read() {
        let (_dir, files) = with_key();
        ensure(&files, NODE).unwrap();
        write_with_mode(&files.private_key, KEY.private_key_to_pem().unwrap(), 0o644);
        assert_eq!(
            ensure(&files, NODE).unwrap(),
            IdentityReport {
                private_key: PrivateKeyOutcome::PermissionsFixed,
                ..all_kept()
            }
        );
        assert_eq!(file::mode(&files.private_key), 0o600);
        assert_eq!(ensure(&files, NODE).unwrap(), all_kept());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn does_not_trust_files_others_could_have_modified() {
        // They are valid, but the private key may not be the agent's.
        let (_dir, files) = empty();
        let key = KEY.private_key_to_pem().unwrap();
        write_with_mode(&files.private_key, &key, 0o620);
        let err = format!("{:#}", ensure(&files, NODE).unwrap_err());
        assert!(err.contains("writable by group or others"), "{err}");
        assert_eq!(fs::read(&files.private_key).unwrap(), key);
        assert_eq!(file::mode(&files.private_key), 0o620);
        assert!(!files.certificate.exists());

        // The others are derived from it, so they can be replaced.
        let (_dir, files) = with_key();
        ensure(&files, NODE).unwrap();
        let public = files.public_key.as_ref().unwrap();
        for path in [public, &files.certificate] {
            write_with_mode(path, fs::read(path).unwrap(), 0o666);
        }
        let report = ensure(&files, NODE).unwrap();
        assert_eq!(report.private_key, PrivateKeyOutcome::Kept);
        for outcome in [report.public_key.unwrap(), report.certificate] {
            assert!(
                matches!(
                    outcome,
                    DerivedFileOutcome::Replaced(ReplaceReason::Invalid(_))
                ),
                "{outcome:?}"
            );
        }
        for path in [public, &files.certificate] {
            assert_eq!(file::mode(path) & 0o022, 0);
        }
        assert_aligned(&files);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn writes_nothing_in_a_directory_others_can_modify() {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};

        let (dir, files) = empty();
        fs::set_permissions(dir.path(), Permissions::from_mode(0o777)).unwrap();
        assert!(ensure(&files, NODE).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

        // The private key is safe, but not the directory of the certificate.
        let (_dir, mut files) = with_key();
        files.certificate = dir.path().join("agent.cert");
        assert!(ensure(&files, NODE).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn writes_no_public_key_when_there_is_no_path_for_it() {
        let (dir, mut files) = with_key();
        files.public_key = None;
        assert_eq!(ensure(&files, NODE).unwrap().public_key, None);
        // The private key and the certificate.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn creates_nothing_without_a_node_id() {
        let (dir, files) = empty();
        assert!(ensure(&files, "").is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
