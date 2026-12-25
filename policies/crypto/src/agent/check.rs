// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Repairing the agent's identity: [`check`].

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use super::{
    AgentFiles,
    config::{AgentConfig, Found, read_node_id},
};
use crate::{
    backend::Backend,
    certificate::{AgentCertificate, CertificateInfo},
    file::{self, Visibility},
    key::{
        PublicKeyHash,
        rsa::{KeyFileState, LegacyPassphrase, RsaKeyFile, RsaPrivateKey},
    },
};

/// What [`check`] did, and the configuration it left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckReport {
    pub actions: CheckActions,
    /// Read once the repairs are done: its [`AgentConfig::problems`] are what needs a
    /// human, such as a missing dedicated HTTPS certificate.
    pub config: AgentConfig,
}

impl CheckReport {
    /// The node has a new key pair, so a new identity: send an inventory.
    pub fn new_key_pair(&self) -> bool {
        self.actions.private_key == PrivateKeyOutcome::Created
    }
}

/// What [`check`] did, file by file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckActions {
    pub private_key: PrivateKeyOutcome,
    /// `None` when there is no public key path.
    pub public_key: Option<DerivedFileOutcome>,
    pub certificate: DerivedFileOutcome,
}

/// What [`check`] did to the private key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivateKeyOutcome {
    Kept,
    /// There was none: the node has a new identity, which the server must learn from
    /// the next inventory.
    Created,
    PassphraseRemoved(LegacyPassphrase),
    /// It was readable by others; it is now readable by its owner only.
    PermissionsFixed,
}

/// What [`check`] did to a file derived from the private key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DerivedFileOutcome {
    Kept,
    Created,
    Replaced(ReplaceReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceReason {
    /// It could not be read or trusted: malformed, or with permissions that let others
    /// modify it. The message says why.
    Invalid(String),
    /// It was made for another key.
    KeyMismatch,
    /// The certificate was made for another node id.
    NodeIdMismatch,
}

/// Makes sure the agent has a private key, and that the public key and the certificate
/// match it and the node id, creating or replacing files as needed; then reads the
/// configuration.
///
/// The private key is the node's identity, so it is only created when missing: one that
/// cannot be read, is too small, or that others could have modified is an error, never
/// silently replaced. The public key and the certificate are derived from it, so they
/// are rebuilt whenever they are missing, unreadable or do not match. A replaced file is
/// not backed up: the caller does it first if it needs to (`agent check` keeps the old
/// certificate). The node id must exist, and nothing else is changed: settings and the
/// dedicated HTTPS certificate belong to the server and the user.
pub fn check<B: Backend>(files: &AgentFiles) -> Result<CheckReport> {
    let node_id = read_node_id(&files.node_id)?;
    let identity = &files.identity;
    let (key, private_key) = ensure_private_key::<B>(&identity.private_key)?;
    let hash = key.info()?.public_key_hash;
    let public_key = identity
        .public_key
        .as_deref()
        .map(|path| ensure_public_key(path, &key, &hash))
        .transpose()?;
    let certificate = ensure_certificate(&identity.certificate, &key, &hash, &node_id)?;
    Ok(CheckReport {
        actions: CheckActions {
            private_key,
            public_key,
            certificate,
        },
        config: AgentConfig::read::<B>(files)?,
    })
}

fn ensure_private_key<B: Backend>(path: &Path) -> Result<(RsaPrivateKey<B>, PrivateKeyOutcome)> {
    let repairable = match Found::read(path, RsaPrivateKey::read_repairable) {
        Found::Missing => {
            let key = RsaPrivateKey::generate_agent_key()?;
            key.write_private(path)?;
            return Ok((key, PrivateKeyOutcome::Created));
        }
        Found::Invalid(reason) => return Err(anyhow!(reason)),
        Found::Valid(repairable) => repairable,
    };
    let outcome = match repairable.state {
        KeyFileState::Correct => PrivateKeyOutcome::Kept,
        KeyFileState::ReadableByOthers => {
            repairable.key.rewrite(path)?;
            PrivateKeyOutcome::PermissionsFixed
        }
        KeyFileState::Encrypted(passphrase) => {
            repairable.key.rewrite(path)?;
            PrivateKeyOutcome::PassphraseRemoved(passphrase)
        }
    };
    Ok((repairable.key, outcome))
}

fn ensure_public_key<B: Backend>(
    path: &Path,
    key: &RsaPrivateKey<B>,
    hash: &PublicKeyHash,
) -> Result<DerivedFileOutcome> {
    let reason = match Found::read(path, RsaKeyFile::read::<B>) {
        Found::Missing => {
            key.write_public(path)?;
            return Ok(DerivedFileOutcome::Created);
        }
        Found::Valid(RsaKeyFile::Public(info)) if info.public_key_hash == *hash => {
            return Ok(DerivedFileOutcome::Kept);
        }
        Found::Valid(RsaKeyFile::Public(_)) => ReplaceReason::KeyMismatch,
        // Possibly another key pair's only copy: not ours to destroy.
        Found::Valid(RsaKeyFile::Private(_) | RsaKeyFile::EncryptedPrivate) => bail!(
            "the public key file '{}' holds a private key: move it away",
            path.display()
        ),
        Found::Invalid(reason) => ReplaceReason::Invalid(reason),
    };
    file::replace(path, &key.public_key_pem()?, Visibility::Public)
        .with_context(|| format!("replacing key file '{}'", path.display()))?;
    Ok(DerivedFileOutcome::Replaced(reason))
}

fn ensure_certificate<B: Backend>(
    path: &Path,
    key: &RsaPrivateKey<B>,
    hash: &PublicKeyHash,
    node_id: &str,
) -> Result<DerivedFileOutcome> {
    let reason = match Found::read(path, CertificateInfo::read::<B>) {
        Found::Missing => {
            AgentCertificate::create(key, node_id)?.write(path)?;
            return Ok(DerivedFileOutcome::Created);
        }
        Found::Valid(info) if info.public_key_hash != *hash => ReplaceReason::KeyMismatch,
        Found::Valid(info) if info.subject_uid.as_deref() != Some(node_id) => {
            ReplaceReason::NodeIdMismatch
        }
        Found::Valid(_) => return Ok(DerivedFileOutcome::Kept),
        Found::Invalid(reason) => ReplaceReason::Invalid(reason),
    };
    let certificate = AgentCertificate::create(key, node_id)?;
    file::replace(path, &certificate.to_pem()?, Visibility::Public)
        .with_context(|| format!("replacing certificate file '{}'", path.display()))?;
    Ok(DerivedFileOutcome::Replaced(reason))
}

#[cfg(all(test, unix))]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, sync::LazyLock};

    use openssl::{rsa::Rsa, symm::Cipher};
    use pretty_assertions::assert_eq;
    use tempfile::TempDir;

    use super::*;
    use crate::{
        agent::{AgentFile, AgentFiles, Problem, files_in},
        key::rsa::RsaKeySize,
    };

    const NODE: &str = "67e00959-ccda-430d-b6c2-ad1f3e89276a";

    /// 2048 bits: generating the agent's 4096-bit keys in every test is slow.
    static KEY: LazyLock<Rsa<openssl::pkey::Private>> =
        LazyLock::new(|| Rsa::generate(2048).unwrap());
    static OTHER_KEY: LazyLock<Rsa<openssl::pkey::Private>> =
        LazyLock::new(|| Rsa::generate(2048).unwrap());

    /// The paths in `dir`, with the node id written: settings files are optional.
    fn files(dir: &TempDir) -> AgentFiles {
        let files = files_in(dir.path());
        write(&files.node_id, format!("{NODE}\n").as_bytes(), 0o644);
        files
    }

    fn write(path: &Path, content: &[u8], mode: u32) {
        fs::write(path, content).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn private_key<B: Backend>(rsa: &Rsa<openssl::pkey::Private>) -> RsaPrivateKey<B> {
        RsaPrivateKey::<B>::from_pem(&rsa.private_key_to_pem().unwrap()).unwrap()
    }

    /// A directory holding `KEY` as private key, and nothing else.
    fn with_key() -> (TempDir, AgentFiles) {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        write(
            &files.identity.private_key,
            &KEY.private_key_to_pem().unwrap(),
            0o600,
        );
        (dir, files)
    }

    fn certificate_for<B: Backend>(rsa: &Rsa<openssl::pkey::Private>, node_id: &str) -> Vec<u8> {
        AgentCertificate::<B>::create(&private_key::<B>(rsa), node_id)
            .unwrap()
            .to_pem()
            .unwrap()
    }

    /// The three files hold one key pair, and the certificate names `NODE`; only the
    /// absence of a server pin is left.
    fn assert_aligned<B: Backend>(files: &AgentFiles) {
        assert_eq!(
            crate::agent::read::<B>(files).unwrap().problems(),
            [Problem::ServerNotAuthenticated]
        );
    }

    fn all_kept() -> CheckActions {
        CheckActions {
            private_key: PrivateKeyOutcome::Kept,
            public_key: Some(DerivedFileOutcome::Kept),
            certificate: DerivedFileOutcome::Kept,
        }
    }

    fn creates_everything_then_keeps_it<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let files = files(&dir);
        let report = check::<B>(&files).unwrap();
        assert_eq!(
            report.actions,
            CheckActions {
                private_key: PrivateKeyOutcome::Created,
                public_key: Some(DerivedFileOutcome::Created),
                certificate: DerivedFileOutcome::Created,
            }
        );
        assert!(report.new_key_pair());
        // The configuration in the report is the one left.
        assert_eq!(report.config, crate::agent::read::<B>(&files).unwrap());
        assert_eq!(
            RsaPrivateKey::<B>::read(&files.identity.private_key)
                .unwrap()
                .info()
                .unwrap()
                .size,
            RsaKeySize::AGENT
        );
        assert_eq!(mode(&files.identity.private_key), 0o600);
        assert_aligned::<B>(&files);

        let report = check::<B>(&files).unwrap();
        assert_eq!(report.actions, all_kept());
        assert!(!report.new_key_pair());
    }

    fn derives_missing_files_from_the_existing_key<B: Backend>() {
        let (_dir, files) = with_key();
        assert_eq!(
            check::<B>(&files).unwrap().actions,
            CheckActions {
                private_key: PrivateKeyOutcome::Kept,
                public_key: Some(DerivedFileOutcome::Created),
                certificate: DerivedFileOutcome::Created,
            }
        );
        assert_aligned::<B>(&files);
        assert_eq!(
            RsaPrivateKey::<B>::read(&files.identity.private_key)
                .unwrap()
                .info()
                .unwrap(),
            private_key::<B>(&KEY).info().unwrap()
        );
    }

    fn repairs_the_private_key_without_changing_it<B: Backend>() {
        let encrypted = KEY
            .private_key_to_pem_passphrase(Cipher::aes_256_cbc(), b"Rudder-dsc passphrase")
            .unwrap();
        for (pem, expected) in [
            (
                encrypted,
                PrivateKeyOutcome::PassphraseRemoved(LegacyPassphrase::RudderDsc),
            ),
            (
                KEY.private_key_to_pem().unwrap(),
                PrivateKeyOutcome::PermissionsFixed,
            ),
        ] {
            let (_dir, files) = with_key();
            write(&files.identity.private_key, &pem, 0o644);
            assert_eq!(check::<B>(&files).unwrap().actions.private_key, expected);
            assert_eq!(mode(&files.identity.private_key), 0o600);
            assert_eq!(
                RsaPrivateKey::<B>::read(&files.identity.private_key)
                    .unwrap()
                    .info()
                    .unwrap(),
                private_key::<B>(&KEY).info().unwrap()
            );
            assert_aligned::<B>(&files);
        }
    }

    fn never_replaces_a_private_key_it_cannot_trust<B: Backend>() {
        let weak = Rsa::generate(2047).unwrap().private_key_to_pem().unwrap();
        for (pem, mode) in [
            // Others could have written it.
            (KEY.private_key_to_pem().unwrap(), 0o666),
            (b"not a key".to_vec(), 0o600),
            (weak, 0o600),
            (KEY.public_key_to_pem_pkcs1().unwrap(), 0o600),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let files = files(&dir);
            write(&files.identity.private_key, &pem, mode);
            assert!(check::<B>(&files).is_err());
            assert_eq!(fs::read(&files.identity.private_key).unwrap(), pem);
            // Nothing is derived from a key that was refused.
            assert!(!files.identity.public_key.as_ref().unwrap().exists());
            assert!(!files.identity.certificate.exists());
        }
    }

    fn replaces_public_keys_that_do_not_match<B: Backend>() {
        let cases = [
            (
                OTHER_KEY.public_key_to_pem_pkcs1().unwrap(),
                0o644,
                ReplaceReason::KeyMismatch,
            ),
            (
                b"garbage".to_vec(),
                0o644,
                ReplaceReason::Invalid(String::new()),
            ),
            // The right key, but others could modify the file.
            (
                KEY.public_key_to_pem_pkcs1().unwrap(),
                0o666,
                ReplaceReason::Invalid(String::new()),
            ),
        ];
        for (pem, file_mode, expected) in cases {
            let (_dir, files) = with_key();
            let public = files.identity.public_key.clone().unwrap();
            write(&public, &pem, file_mode);
            let outcome = check::<B>(&files).unwrap().actions.public_key.unwrap();
            match (&outcome, &expected) {
                (
                    DerivedFileOutcome::Replaced(ReplaceReason::Invalid(_)),
                    ReplaceReason::Invalid(_),
                ) => {}
                _ => assert_eq!(outcome, DerivedFileOutcome::Replaced(expected)),
            }
            assert_eq!(mode(&public) & 0o022, 0);
            assert_aligned::<B>(&files);
        }
    }

    fn keeps_a_public_key_in_another_format<B: Backend>() {
        let (_dir, files) = with_key();
        let spki = openssl::pkey::PKey::from_rsa(KEY.clone())
            .unwrap()
            .public_key_to_pem()
            .unwrap();
        write(files.identity.public_key.as_ref().unwrap(), &spki, 0o644);
        write(
            &files.identity.certificate,
            &certificate_for::<B>(&KEY, NODE),
            0o644,
        );
        assert_eq!(check::<B>(&files).unwrap().actions, all_kept());
    }

    fn refuses_to_overwrite_a_private_key_at_the_public_key_path<B: Backend>() {
        let (_dir, files) = with_key();
        let public = files.identity.public_key.clone().unwrap();
        let pem = OTHER_KEY.private_key_to_pem().unwrap();
        write(&public, &pem, 0o600);
        let err = format!("{:#}", check::<B>(&files).unwrap_err());
        assert!(err.contains("holds a private key"), "{err}");
        assert_eq!(fs::read(&public).unwrap(), pem);
    }

    fn replaces_certificates_that_do_not_match<B: Backend>() {
        for (pem, expected) in [
            (
                certificate_for::<B>(&OTHER_KEY, NODE),
                ReplaceReason::KeyMismatch,
            ),
            (
                certificate_for::<B>(&KEY, "root"),
                ReplaceReason::NodeIdMismatch,
            ),
        ] {
            let (_dir, files) = with_key();
            write(&files.identity.certificate, &pem, 0o644);
            assert_eq!(
                check::<B>(&files).unwrap().actions.certificate,
                DerivedFileOutcome::Replaced(expected)
            );
            assert_aligned::<B>(&files);
        }

        let (_dir, files) = with_key();
        write(&files.identity.certificate, b"garbage", 0o644);
        assert!(matches!(
            check::<B>(&files).unwrap().actions.certificate,
            DerivedFileOutcome::Replaced(ReplaceReason::Invalid(_))
        ));
        assert_aligned::<B>(&files);
    }

    fn writes_no_public_key_when_there_is_no_path_for_it<B: Backend>() {
        let (dir, mut files) = with_key();
        files.identity.public_key = None;
        let report = check::<B>(&files).unwrap();
        assert_eq!(report.actions.public_key, None);
        assert_eq!(report.config.identity.public_key, None);
        // uuid.hive, the private key and the certificate.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    fn needs_a_node_id<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let files = files_in(dir.path());
        let err = format!("{:#}", check::<B>(&files).unwrap_err());
        assert!(err.contains("uuid.hive"), "{err}");
        // Not even a key is created.
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    fn leaves_what_it_cannot_fix_to_the_report<B: Backend>() {
        let (_dir, files) = with_key();
        write(&files.https_client.certificate, b"user certificate", 0o644);
        let report = check::<B>(&files).unwrap();
        assert_eq!(
            report.config.problems(),
            [
                Problem::Missing(AgentFile::HttpsKey),
                Problem::ServerNotAuthenticated
            ]
        );
    }

    crate::backend_tests!(
        creates_everything_then_keeps_it,
        derives_missing_files_from_the_existing_key,
        repairs_the_private_key_without_changing_it,
        never_replaces_a_private_key_it_cannot_trust,
        replaces_public_keys_that_do_not_match,
        keeps_a_public_key_in_another_format,
        refuses_to_overwrite_a_private_key_at_the_public_key_path,
        replaces_certificates_that_do_not_match,
        writes_no_public_key_when_there_is_no_path_for_it,
        needs_a_node_id,
        leaves_what_it_cannot_fix_to_the_report,
    );
}
