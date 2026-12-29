// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! RSA keys: the agent, relay and server key pairs (`localhost.priv` / `localhost.pub`).

use std::fmt;
use std::path::Path;

use anyhow::{Context, Result, bail};
use zeroize::Zeroizing;

use crate::backend::{Backend, KeyAlgorithm, PrivateKey, PrivateKeyPem, PublicKey};
use crate::file::{self, ReadFile, Visibility};
use crate::{key::PublicKeyHash, pem};

/// Size of an RSA key: the length of its modulus, never below [`Self::MINIMUM`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RsaKeySize(u32);

impl RsaKeySize {
    /// Smallest key accepted anywhere (`docs/security/pqc.md`, phase 1): the size of
    /// agents installed before 4.3. Moving it to 3072 is left for a major release.
    pub const MINIMUM: Self = Self(2048);

    /// Size of the keys the agent creates (`cf-key -T 4096`, `openssl genrsa 4096` on
    /// Windows).
    pub const AGENT: Self = Self(4096);

    /// The size of an RSA key, which must be at least [`Self::MINIMUM`]: the one check
    /// every key read or loaded by this crate goes through.
    pub(crate) fn of(key: &PublicKey) -> Result<Self> {
        let modulus = match &key.algorithm {
            KeyAlgorithm::Rsa { modulus, .. } => modulus,
            KeyAlgorithm::Other(algorithm) => {
                bail!("expected an RSA key, found a key of type {algorithm}")
            }
        };
        let bits = bit_length(modulus);
        if bits < Self::MINIMUM.0 {
            bail!(
                "the RSA key is {bits} bits long, below the minimum of {}: \
                 replace the key pair",
                Self::MINIMUM
            );
        }
        Ok(Self(bits))
    }

    pub fn bits(self) -> u32 {
        self.0
    }
}

/// The number of significant bits of a big-endian integer.
fn bit_length(be: &[u8]) -> u32 {
    let be = &be[be.iter().take_while(|&&b| b == 0).count()..];
    match be.first() {
        None => 0,
        Some(first) => u32::try_from(be.len() * 8).unwrap_or(u32::MAX) - first.leading_zeros(),
    }
}

impl fmt::Display for RsaKeySize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bits", self.0)
    }
}

/// The digest CFEngine names an RSA key by: MD5 of the modulus then the exponent, each as
/// minimal big-endian bytes (`HashNewFromKey` in CFEngine, `Certificate.cfengineMd5Digest`
/// in the webapp). It displays as `MD5=<hex>`, as in `ppkeys/root-MD5=<hex>.pub` and
/// `admit_keys`.
///
/// Inherited from CFEngine, for interoperating with it only: it names a key, it does not
/// authenticate one. Never compare keys by it; use [`PublicKeyHash`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CfengineKeyDigest([u8; 16]);

impl CfengineKeyDigest {
    /// `None` when the backend cannot compute MD5, as OpenSSL with its FIPS provider:
    /// the digest is only needed to talk to CFEngine, so it must not prevent reading the
    /// key.
    fn of<B: Backend>(modulus: &[u8], public_exponent: &[u8]) -> Option<Self> {
        B::md5(&[modulus, public_exponent]).map(Self)
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl fmt::Display for CfengineKeyDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MD5=")?;
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// What can be read from an RSA key without its private part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsaKeyInfo {
    pub size: RsaKeySize,
    pub public_key_hash: PublicKeyHash,
    /// `None` when MD5 is not available, see [`CfengineKeyDigest`].
    pub cfengine_digest: Option<CfengineKeyDigest>,
}

impl RsaKeyInfo {
    fn of<B: Backend>(key: &PublicKey) -> Result<Self> {
        let size = RsaKeySize::of(key)?;
        let KeyAlgorithm::Rsa {
            modulus,
            public_exponent,
        } = &key.algorithm
        else {
            unreachable!("checked by RsaKeySize::of")
        };
        Ok(Self {
            size,
            public_key_hash: PublicKeyHash::of::<B>(key),
            cfengine_digest: CfengineKeyDigest::of::<B>(modulus, public_exponent),
        })
    }
}

/// Content of an RSA key file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RsaKeyFile {
    Public(RsaKeyInfo),
    Private(RsaKeyInfo),
    /// A private key encrypted with a passphrase: nothing more can be read without it.
    /// An encrypted PKCS#8 file does not even tell its algorithm, so this may not be RSA.
    EncryptedPrivate,
}

impl RsaKeyFile {
    /// Reads a key file, and fails if anyone but its owner could modify it, or read it
    /// when it holds a private key.
    pub fn read<B: Backend>(path: &Path) -> Result<Self> {
        let file = ReadFile::read(path)
            .with_context(|| format!("reading key file '{}'", path.display()))?;
        let key = Self::from_pem::<B>(file.content())
            .with_context(|| format!("parsing key file '{}'", path.display()))?;
        file.check_access(key.visibility())
            .with_context(|| format!("unsafe permissions on key file '{}'", path.display()))?;
        Ok(key)
    }

    fn visibility(&self) -> Visibility {
        match self {
            Self::Public(_) => Visibility::Public,
            Self::Private(_) | Self::EncryptedPrivate => Visibility::Private,
        }
    }

    pub fn from_pem<B: Backend>(pem: &[u8]) -> Result<Self> {
        Ok(match ParsedKey::<B>::from_pem(pem)? {
            ParsedKey::Public(key) => Self::Public(RsaKeyInfo::of::<B>(&key)?),
            ParsedKey::Private(key) => Self::Private(RsaPrivateKey::<B>::checked(key)?.info()?),
            ParsedKey::EncryptedPrivate => Self::EncryptedPrivate,
        })
    }
}

/// An RSA private key held in memory, to create a key pair and its certificate.
///
/// The key is only ever written as PEM, by [`Self::private_key_pem`] or
/// [`Self::write_private`]: no `Debug` or `Display` shows it.
pub struct RsaPrivateKey<B: Backend>(B::RsaPrivateKey);

impl<B: Backend> fmt::Debug for RsaPrivateKey<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RsaPrivateKey(..)")
    }
}

impl<B: Backend> RsaPrivateKey<B> {
    /// Creates a key of [`RsaKeySize::AGENT`] bits, from the backend's CSPRNG.
    pub fn generate_agent_key() -> Result<Self> {
        Ok(Self(B::generate_rsa_key(RsaKeySize::AGENT.bits())?))
    }

    /// Reads an unencrypted private key, and fails unless only its owner can access the
    /// file.
    pub fn read(path: &Path) -> Result<Self> {
        let file = ReadFile::read(path)
            .with_context(|| format!("reading key file '{}'", path.display()))?;
        file.check_access(Visibility::Private)
            .with_context(|| format!("unsafe permissions on key file '{}'", path.display()))?;
        Self::from_pem(file.content())
            .with_context(|| format!("parsing key file '{}'", path.display()))
    }

    pub fn from_pem(pem: &[u8]) -> Result<Self> {
        match ParsedKey::<B>::from_pem(pem)? {
            ParsedKey::Private(key) => Self::checked(key),
            ParsedKey::Public(_) => bail!("expected a private key, found a public key"),
            ParsedKey::EncryptedPrivate => bail!(
                "the private key is encrypted: remove its passphrase first, see \
                 `RsaPrivateKey::remove_legacy_passphrase`"
            ),
        }
    }

    /// Rewrites a private key encrypted with a [`LegacyPassphrase`] without it. The file
    /// is replaced atomically by one only trusted accounts can access, whatever the old
    /// one allowed.
    ///
    /// The old file may be readable by others: its constant passphrase protected
    /// nothing, and the new file fixes that. It must not be writable by others, or the
    /// key may not be the agent's own.
    pub fn remove_legacy_passphrase(path: &Path) -> Result<PassphraseRemoval> {
        let repairable = Self::read_repairable(path)?;
        match repairable.state {
            KeyFileState::Encrypted(passphrase) => {
                repairable.key.rewrite(path)?;
                Ok(PassphraseRemoval::Removed(passphrase))
            }
            KeyFileState::ReadableByOthers | KeyFileState::Correct => {
                Ok(PassphraseRemoval::NotEncrypted)
            }
        }
    }

    /// Reads a private key file that may need repairing: encrypted with a legacy
    /// passphrase, or readable by others. Anything else wrong with it is an error: the
    /// file must not be writable by others, or the key may not be the agent's own.
    pub(crate) fn read_repairable(path: &Path) -> Result<RepairableKey<B>> {
        let file = ReadFile::read(path)
            .with_context(|| format!("reading key file '{}'", path.display()))?;
        file.check_access(Visibility::Public)
            .with_context(|| format!("unsafe permissions on key file '{}'", path.display()))?;
        let parsed = ParsedKey::<B>::from_pem(file.content())
            .with_context(|| format!("parsing key file '{}'", path.display()))?;
        let (key, state) = match parsed {
            ParsedKey::Private(key) => {
                let key = Self::checked(key)
                    .with_context(|| format!("parsing key file '{}'", path.display()))?;
                let state = match file.check_access(Visibility::Private) {
                    Ok(()) => KeyFileState::Correct,
                    Err(_) => KeyFileState::ReadableByOthers,
                };
                (key, state)
            }
            ParsedKey::Public(_) => bail!(
                "expected a private key in '{}', found a public key",
                path.display()
            ),
            ParsedKey::EncryptedPrivate => {
                let (key, passphrase) = Self::decrypt_legacy(file.content())
                    .with_context(|| format!("decrypting key file '{}'", path.display()))?;
                (key, KeyFileState::Encrypted(passphrase))
            }
        };
        Ok(RepairableKey { key, state })
    }

    /// Replaces the key file atomically by the unencrypted key, readable by its owner only.
    pub(crate) fn rewrite(&self, path: &Path) -> Result<()> {
        file::replace(path, &self.private_key_pem()?, Visibility::Private)
            .with_context(|| format!("replacing key file '{}'", path.display()))
    }

    fn decrypt_legacy(pem: &[u8]) -> Result<(Self, LegacyPassphrase)> {
        for passphrase in LegacyPassphrase::ALL {
            if let Ok(key) = B::decrypt_private_key_pem(pem, passphrase.as_bytes()) {
                return Ok((Self::checked(key)?, passphrase));
            }
        }
        bail!("the private key is not encrypted with a known legacy passphrase")
    }

    /// An RSA key of at least [`RsaKeySize::MINIMUM`].
    fn checked(key: PrivateKey<B::RsaPrivateKey>) -> Result<Self> {
        match key {
            PrivateKey::Rsa(key) => {
                RsaKeySize::of(&B::rsa_public_key(&key)?)?;
                Ok(Self(key))
            }
            PrivateKey::Other(algorithm) => {
                bail!("expected an RSA key, found a key of type {algorithm}")
            }
        }
    }

    pub fn info(&self) -> Result<RsaKeyInfo> {
        RsaKeyInfo::of::<B>(&self.public_key()?)
    }

    pub(crate) fn public_key(&self) -> Result<PublicKey> {
        B::rsa_public_key(&self.0)
    }

    /// PKCS#1 `RSA PRIVATE KEY`, unencrypted: the format of `localhost.priv` once
    /// `agent check` has removed the legacy passphrase.
    pub fn private_key_pem(&self) -> Result<Zeroizing<Vec<u8>>> {
        B::rsa_private_key_to_pem(&self.0)
    }

    /// PKCS#1 `RSA PUBLIC KEY`: the format of `localhost.pub`
    /// (`openssl rsa -RSAPublicKey_out`).
    pub fn public_key_pem(&self) -> Result<Vec<u8>> {
        B::rsa_public_key_to_pem(&self.0)
    }

    /// Writes the private key to a new file, readable by its owner only.
    pub fn write_private(&self, path: &Path) -> Result<()> {
        file::create(path, &self.private_key_pem()?, Visibility::Private)
            .with_context(|| format!("creating key file '{}'", path.display()))
    }

    /// Writes the public key to a new file.
    pub fn write_public(&self, path: &Path) -> Result<()> {
        file::create(path, &self.public_key_pem()?, Visibility::Public)
            .with_context(|| format!("creating key file '{}'", path.display()))
    }

    pub(crate) fn backend_key(&self) -> &B::RsaPrivateKey {
        &self.0
    }
}

/// The constant passphrases agents have encrypted their private key with. Every
/// installation used the same one, so they protected nothing: keys are now stored
/// unencrypted and protected by file permissions only (`docs/security/pqc.md`, phase 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyPassphrase {
    /// Linux agents, inherited from CFEngine. `agent check` already removes it.
    Cfengine,
    /// Windows agents (`openssl genrsa -aes256` in `Invoke-RudderAgentCheck.ps1`).
    RudderDsc,
}

impl LegacyPassphrase {
    const ALL: [Self; 2] = [Self::Cfengine, Self::RudderDsc];

    fn as_bytes(self) -> &'static [u8] {
        match self {
            Self::Cfengine => b"Cfengine passphrase",
            Self::RudderDsc => b"Rudder-dsc passphrase",
        }
    }
}

/// A private key read from a file that may need rewriting.
pub(crate) struct RepairableKey<B: Backend> {
    pub(crate) key: RsaPrivateKey<B>,
    pub(crate) state: KeyFileState,
}

/// Whether an agent private key file is as `agent check` leaves it. Anything worse than
/// these is an error when reading it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyFileState {
    Correct,
    /// Unencrypted, but others may read it.
    ReadableByOthers,
    Encrypted(LegacyPassphrase),
}

/// What [`RsaPrivateKey::remove_legacy_passphrase`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassphraseRemoval {
    /// The key was already unencrypted; the file was left untouched.
    NotEncrypted,
    /// The key was encrypted with this passphrase, and the file now holds it unencrypted.
    Removed(LegacyPassphrase),
}

/// A key as the backend parsed it, before its algorithm and size are checked.
enum ParsedKey<B: Backend> {
    Public(PublicKey),
    Private(PrivateKey<B::RsaPrivateKey>),
    EncryptedPrivate,
}

impl<B: Backend> ParsedKey<B> {
    /// Accepts the PEM encodings of an RSA key, told apart by their label:
    /// `RSA PUBLIC KEY` (written by CFEngine for `localhost.pub`), `PUBLIC KEY`,
    /// `RSA PRIVATE KEY` (written by CFEngine for `localhost.priv`), `PRIVATE KEY` and
    /// `ENCRYPTED PRIVATE KEY`.
    fn from_pem(pem: &[u8]) -> Result<Self> {
        match pem::single_label(pem)? {
            b"RSA PUBLIC KEY" | b"PUBLIC KEY" => Ok(Self::Public(B::public_key_from_pem(pem)?)),
            b"RSA PRIVATE KEY" | b"PRIVATE KEY" | b"ENCRYPTED PRIVATE KEY" => {
                Ok(match B::private_key_from_pem(pem)? {
                    PrivateKeyPem::Clear(key) => Self::Private(key),
                    PrivateKeyPem::Encrypted => Self::EncryptedPrivate,
                })
            }
            other => bail!("unsupported PEM type '{}'", String::from_utf8_lossy(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use openssl::{
        ec::{EcGroup, EcKey},
        hash::{MessageDigest, hash},
        nid::Nid,
        pkey::{PKey, Private},
        rsa::Rsa,
        symm::Cipher,
    };
    use pretty_assertions::assert_eq;

    use super::*;

    /// Generated with `openssl genrsa -traditional 2048` then `openssl rsa -RSAPublicKey_out`,
    /// the format of `localhost.pub`.
    const CLI_PKCS1_PUBLIC: &str = "-----BEGIN RSA PUBLIC KEY-----
MIIBCgKCAQEAxXEhWLCYeMO8UuqNGhHttWlNw1OTq3BkxGMejQxh7U3opOt8aFh7
tBAeaU8iTT0Ic6mWqwvVvl9hQpQTagpx0uRGFX0Vir+3YjBO2jIYfZRm+eVRmBpJ
1r8hZdvf0IbcM4MOLz9Xz2XnTFM+IyroHxDIWPxkdIaDBijPKQKgiZrygJjFTjkq
kJa7TsATZ7Ukb5lP2APykhYXUegp3AOaKqtwn0Ds3CWRYI9BwdiMdh8kRke+P2ea
UQEm8y5UI2T03nrV95fpQS2wjk9/Pv71wELTsuXQWIBMpE+EQj56MelpbKWk1UDt
VxD9YGrFOvkLZhOiERZjE8/xUMf4hphjTQIDAQAB
-----END RSA PUBLIC KEY-----
";
    /// `openssl rsa -pubout -outform der | openssl dgst -sha256 -binary | base64`, the
    /// computation documented for `--pinnedpubkey`.
    const CLI_PIN: &str = "sha256//M/5JLIweXlkuIDiSl7mrcJ4CPGky6FEJ8h/PZMzo9yM=";

    // Generating RSA keys is slow: share one between tests.
    static KEY: LazyLock<PKey<Private>> =
        LazyLock::new(|| PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap());
    /// One bit below [`RsaKeySize::MINIMUM`].
    static WEAK_KEY: LazyLock<PKey<Private>> =
        LazyLock::new(|| PKey::from_rsa(Rsa::generate(2047).unwrap()).unwrap());

    fn refuses_keys_below_the_minimum_size<B: Backend>() {
        let rsa = WEAK_KEY.rsa().unwrap();
        for pem in [
            rsa.public_key_to_pem_pkcs1().unwrap(),
            WEAK_KEY.public_key_to_pem().unwrap(),
            rsa.private_key_to_pem().unwrap(),
            WEAK_KEY.private_key_to_pem_pkcs8().unwrap(),
        ] {
            let err = RsaKeyFile::from_pem::<B>(&pem).unwrap_err().to_string();
            assert!(err.contains("2047 bits long, below the minimum"), "{err}");
        }
        // Nor can such a key be loaded to make a certificate.
        assert!(RsaPrivateKey::<B>::from_pem(&rsa.private_key_to_pem().unwrap()).is_err());
        // The minimum itself passes: `KEY` is 2048 bits.
        assert_eq!(expected_info().size, RsaKeySize::MINIMUM);
    }

    /// The key of `cert-nodeid-ok-linux.pem` in the webapp's `CertificateTest`
    /// (`openssl x509 -pubkey -noout`), whose digests that test pins: both implementations
    /// must agree.
    const WEBAPP_SPKI_PUBLIC: &str = "-----BEGIN PUBLIC KEY-----
MIICIjANBgkqhkiG9w0BAQEFAAOCAg8AMIICCgKCAgEAr5q/ANgHTjx4qlGIicAf
NVszgPehGVNFuPXpEBua+Ju3zHIyMUDufXrN6LcXv+nXf2mPCaakIgTeF8hlrWPH
us3MT0z6zhftSGm0RGJsP/SmGzgQso/QNszy/Lqnh73fa2+FT/FjL9zA2vKW5Mxn
iB38EMIswd5FBMERlMOLUQIphWQ5w/UXzbOzfKdci7zAIFWqOLvwe7N6GF/3z34F
B8lNIbMADezZ9YwEPfEn/TFBpgc70BICXD6KatJeWOB/PnEdJOO7jUrOKvqrveKO
8ZkY3lQ9lThcWTmYlZsezCbXWeV+sRw5jut2mULvyy6hRNm0//o5vt5dP1Y/PtUC
11eX/SC1TQPgiCjcWBy6vLVfNoaMLWV7r9qJoUDZpxHcTOAEt7O1d4QBhWYp88sI
mvUHioIBB4SXvyr9U25Xd66oddwHHMSamwRA5iarRIoj3JdFGggn5PWE25laUgYE
in4SAIWEiNfyjskF0HvpktzSJvXpksmMwhmkOIlrhlBK/v8fvpK8+zm/vtaNEQC1
oS8s8RsGiSAolVuAHnHk08JDs+vj/B+a4eHWsPKf5aUPGMrO4LM7wNj5fA0cndg4
Zqoe6lhczX+2yuSj3ocAPHywrwEAZKH+zLkjDcWQDKrop23VP5ZHSBPjzDaWoasu
TMxj9Ih0Zj0RBqmiIaj3maMCAwEAAQ==
-----END PUBLIC KEY-----
";

    /// The information about `KEY`, as OpenSSL computes it.
    fn expected_info() -> RsaKeyInfo {
        let rsa = KEY.rsa().unwrap();
        let digest = hash(
            MessageDigest::md5(),
            &[rsa.n().to_vec(), rsa.e().to_vec()].concat(),
        )
        .unwrap();
        RsaKeyInfo {
            size: RsaKeySize(2048),
            public_key_hash: PublicKeyHash::of_openssl(&KEY),
            cfengine_digest: Some(CfengineKeyDigest(digest[..].try_into().unwrap())),
        }
    }

    fn digests_match_the_webapp<B: Backend>() {
        let RsaKeyFile::Public(info) =
            RsaKeyFile::from_pem::<B>(WEBAPP_SPKI_PUBLIC.as_bytes()).unwrap()
        else {
            panic!("expected a public key");
        };
        assert_eq!(info.size.bits(), 4096);
        assert_eq!(
            info.public_key_hash.to_string(),
            "sha256//hT8Eme1WclKhxW2J9npkysfIZJhyW+xLcYdpDDTZHCo="
        );
        assert_eq!(
            info.cfengine_digest.map(|d| d.to_string()).as_deref(),
            Some("MD5=b879ed3382a3a7a2630eaac57b5e8812")
        );
    }

    fn hash_matches_the_openssl_cli_pin<B: Backend>() {
        let RsaKeyFile::Public(info) =
            RsaKeyFile::from_pem::<B>(CLI_PKCS1_PUBLIC.as_bytes()).unwrap()
        else {
            panic!("expected a public key");
        };
        assert_eq!(info.size.bits(), 2048);
        assert_eq!(info.public_key_hash.to_string(), CLI_PIN);
    }

    fn reads_public_keys<B: Backend>() {
        let rsa = KEY.rsa().unwrap();
        for pem in [
            rsa.public_key_to_pem_pkcs1().unwrap(),
            KEY.public_key_to_pem().unwrap(),
        ] {
            assert_eq!(
                RsaKeyFile::from_pem::<B>(&pem).unwrap(),
                RsaKeyFile::Public(expected_info())
            );
        }
    }

    fn reads_private_keys<B: Backend>() {
        for pem in [
            KEY.rsa().unwrap().private_key_to_pem().unwrap(),
            KEY.private_key_to_pem_pkcs8().unwrap(),
        ] {
            assert_eq!(
                RsaKeyFile::from_pem::<B>(&pem).unwrap(),
                RsaKeyFile::Private(expected_info())
            );
        }
    }

    fn detects_encrypted_private_keys<B: Backend>() {
        // Legacy CFEngine keys are encrypted with this passphrase.
        let passphrase = b"Cfengine passphrase";
        for pem in [
            KEY.rsa()
                .unwrap()
                .private_key_to_pem_passphrase(Cipher::des_ede3_cbc(), passphrase)
                .unwrap(),
            KEY.private_key_to_pem_pkcs8_passphrase(Cipher::aes_256_cbc(), passphrase)
                .unwrap(),
        ] {
            assert_eq!(
                RsaKeyFile::from_pem::<B>(&pem).unwrap(),
                RsaKeyFile::EncryptedPrivate
            );
        }
    }

    fn rejects_other_algorithms<B: Backend>() {
        let ec =
            EcKey::generate(&EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap()).unwrap();
        let ec = PKey::from_ec_key(ec).unwrap();
        for pem in [
            ec.private_key_to_pem_pkcs8().unwrap(),
            ec.public_key_to_pem().unwrap(),
        ] {
            let err = RsaKeyFile::from_pem::<B>(&pem).unwrap_err().to_string();
            assert!(err.starts_with("expected an RSA key"), "{err}");
        }
    }

    fn rejects_what_is_not_a_pem_key<B: Backend>() {
        for pem in [
            &b""[..],
            b"garbage",
            b"\n-----BEGIN RSA PUBLIC KEY-----\n",
            // The public part is what OpenSSL would read; the permissions would be
            // checked for a public key.
            &[
                CLI_PKCS1_PUBLIC.as_bytes(),
                &KEY.private_key_to_pem_pkcs8().unwrap(),
            ]
            .concat(),
            b"-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n",
            b"-----BEGIN RSA PRIVATE KEY-----\nnot base64\n-----END RSA PRIVATE KEY-----\n",
        ] {
            assert!(RsaKeyFile::from_pem::<B>(pem).is_err());
        }
    }

    fn read_names_the_file_on_error<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("localhost.pub");
        let err = format!("{:#}", RsaKeyFile::read::<B>(&path).unwrap_err());
        assert!(err.contains("localhost.pub"), "{err}");
    }

    /// The visibility used for the permission check comes from the content, not from the
    /// file name: a private key named `.pub` still has to be private.
    #[cfg(unix)]
    fn read_checks_permissions_against_the_content<B: Backend>() {
        use std::{
            fs::{self, Permissions},
            os::unix::fs::PermissionsExt,
        };

        let dir = tempfile::tempdir().unwrap();
        let public = dir.path().join("localhost.pub");
        let private = dir.path().join("localhost.priv");
        fs::write(&public, CLI_PKCS1_PUBLIC).unwrap();
        fs::write(&private, KEY.rsa().unwrap().private_key_to_pem().unwrap()).unwrap();

        for path in [&public, &private] {
            fs::set_permissions(path, Permissions::from_mode(0o644)).unwrap();
        }
        assert!(matches!(
            RsaKeyFile::read::<B>(&public).unwrap(),
            RsaKeyFile::Public(_)
        ));
        let err = format!("{:#}", RsaKeyFile::read::<B>(&private).unwrap_err());
        assert!(err.contains("unsafe permissions"), "{err}");

        fs::set_permissions(&private, Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            RsaKeyFile::read::<B>(&private).unwrap(),
            RsaKeyFile::Private(expected_info())
        );
    }

    fn generates_agent_keys_in_the_agent_formats<B: Backend>() {
        let key = RsaPrivateKey::<B>::generate_agent_key().unwrap();
        let info = key.info().unwrap();
        assert_eq!(info.size, RsaKeySize::AGENT);

        let private = key.private_key_pem().unwrap();
        assert!(private.starts_with(b"-----BEGIN RSA PRIVATE KEY-----\n"));
        assert_eq!(
            RsaKeyFile::from_pem::<B>(&private).unwrap(),
            RsaKeyFile::Private(info.clone())
        );
        let public = key.public_key_pem().unwrap();
        assert!(public.starts_with(b"-----BEGIN RSA PUBLIC KEY-----\n"));
        assert_eq!(
            RsaKeyFile::from_pem::<B>(&public).unwrap(),
            RsaKeyFile::Public(info)
        );
    }

    fn private_key_reads_only_unencrypted_rsa_private_keys<B: Backend>() {
        let pem = KEY.private_key_to_pem_pkcs8().unwrap();
        assert_eq!(
            RsaPrivateKey::<B>::from_pem(&pem).unwrap().info().unwrap(),
            expected_info()
        );
        assert_eq!(
            format!("{:?}", RsaPrivateKey::<B>::from_pem(&pem).unwrap()),
            "RsaPrivateKey(..)"
        );

        let ec =
            EcKey::generate(&EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap()).unwrap();
        for pem in [
            KEY.public_key_to_pem().unwrap(),
            KEY.private_key_to_pem_pkcs8_passphrase(Cipher::aes_256_cbc(), b"passphrase")
                .unwrap(),
            PKey::from_ec_key(ec)
                .unwrap()
                .private_key_to_pem_pkcs8()
                .unwrap(),
        ] {
            assert!(RsaPrivateKey::<B>::from_pem(&pem).is_err());
        }
    }

    fn writes_a_key_pair_that_reads_back<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("localhost.priv");
        let public = dir.path().join("localhost.pub");
        let key = RsaPrivateKey::<B>::from_pem(&KEY.private_key_to_pem_pkcs8().unwrap()).unwrap();
        key.write_private(&private).unwrap();
        key.write_public(&public).unwrap();

        assert_eq!(
            RsaKeyFile::read::<B>(&private).unwrap(),
            RsaKeyFile::Private(expected_info())
        );
        assert_eq!(
            RsaKeyFile::read::<B>(&public).unwrap(),
            RsaKeyFile::Public(expected_info())
        );
        assert_eq!(
            RsaPrivateKey::<B>::read(&private).unwrap().info().unwrap(),
            expected_info()
        );
        // An existing key is never replaced.
        assert!(key.write_private(&private).is_err());
    }

    mod remove_legacy_passphrase {
        use std::fs;

        use pretty_assertions::assert_eq;

        use super::*;

        /// Writes a legacy key file, readable by others as legacy keys may be (fixed by the
        /// rewrite), but writable by its owner only, whatever the umask.
        fn write_legacy(path: &Path, pem: &[u8]) {
            fs::write(path, pem).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
            }
        }

        fn read_back<B: Backend>(path: &Path) -> RsaKeyInfo {
            RsaPrivateKey::<B>::read(path).unwrap().info().unwrap()
        }

        /// The legacy formats: CFEngine's encrypted PKCS#1, and what `openssl genrsa
        /// -aes256` writes on Windows (PKCS#8 with OpenSSL 3, PKCS#1 with AES before).
        fn encrypted(passphrase: &[u8]) -> [Vec<u8>; 3] {
            let rsa = KEY.rsa().unwrap();
            [
                rsa.private_key_to_pem_passphrase(Cipher::des_ede3_cbc(), passphrase)
                    .unwrap(),
                rsa.private_key_to_pem_passphrase(Cipher::aes_256_cbc(), passphrase)
                    .unwrap(),
                KEY.private_key_to_pem_pkcs8_passphrase(Cipher::aes_256_cbc(), passphrase)
                    .unwrap(),
            ]
        }

        fn removes_known_passphrases<B: Backend>() {
            for (passphrase, bytes) in [
                (LegacyPassphrase::Cfengine, &b"Cfengine passphrase"[..]),
                (LegacyPassphrase::RudderDsc, b"Rudder-dsc passphrase"),
            ] {
                for pem in encrypted(bytes) {
                    let dir = tempfile::tempdir().unwrap();
                    let path = dir.path().join("localhost.priv");
                    write_legacy(&path, &pem);

                    assert_eq!(
                        RsaPrivateKey::<B>::remove_legacy_passphrase(&path).unwrap(),
                        PassphraseRemoval::Removed(passphrase)
                    );
                    assert_eq!(read_back::<B>(&path), expected_info());
                    assert!(
                        fs::read(&path)
                            .unwrap()
                            .starts_with(b"-----BEGIN RSA PRIVATE KEY-----\n")
                    );
                    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
                }
            }
        }

        fn leaves_unencrypted_keys_untouched<B: Backend>() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("localhost.priv");
            let pem = KEY.private_key_to_pem_pkcs8().unwrap();
            write_legacy(&path, &pem);
            assert_eq!(
                RsaPrivateKey::<B>::remove_legacy_passphrase(&path).unwrap(),
                PassphraseRemoval::NotEncrypted
            );
            assert_eq!(fs::read(&path).unwrap(), pem);
        }

        fn refuses_unknown_passphrases_and_public_keys<B: Backend>() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("localhost.priv");
            for (pem, expected) in [
                (
                    encrypted(b"another passphrase")[2].clone(),
                    "not encrypted with a known legacy passphrase",
                ),
                (KEY.public_key_to_pem().unwrap(), "found a public key"),
            ] {
                write_legacy(&path, &pem);
                let err = format!(
                    "{:#}",
                    RsaPrivateKey::<B>::remove_legacy_passphrase(&path).unwrap_err()
                );
                assert!(err.contains(expected), "{err}");
                assert_eq!(fs::read(&path).unwrap(), pem);
            }
        }

        fn refuses_keys_below_the_minimum_size<B: Backend>() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("localhost.priv");
            let pem = WEAK_KEY
                .private_key_to_pem_pkcs8_passphrase(
                    Cipher::aes_256_cbc(),
                    b"Rudder-dsc passphrase",
                )
                .unwrap();
            write_legacy(&path, &pem);
            let err = format!(
                "{:#}",
                RsaPrivateKey::<B>::remove_legacy_passphrase(&path).unwrap_err()
            );
            assert!(err.contains("below the minimum"), "{err}");
            assert_eq!(fs::read(&path).unwrap(), pem);
        }

        #[cfg(unix)]
        fn refuses_keys_others_could_have_written<B: Backend>() {
            use std::os::unix::fs::PermissionsExt;

            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("localhost.priv");
            fs::write(&path, &encrypted(b"Cfengine passphrase")[0]).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
            let err = format!(
                "{:#}",
                RsaPrivateKey::<B>::remove_legacy_passphrase(&path).unwrap_err()
            );
            assert!(err.contains("unsafe permissions"), "{err}");
        }

        crate::backend_tests!(
            removes_known_passphrases,
            leaves_unencrypted_keys_untouched,
            refuses_unknown_passphrases_and_public_keys,
            refuses_keys_below_the_minimum_size,
            #[cfg(unix)]
            refuses_keys_others_could_have_written,
        );
    }

    crate::backend_tests!(
        refuses_keys_below_the_minimum_size,
        digests_match_the_webapp,
        hash_matches_the_openssl_cli_pin,
        reads_public_keys,
        reads_private_keys,
        detects_encrypted_private_keys,
        rejects_other_algorithms,
        rejects_what_is_not_a_pem_key,
        read_names_the_file_on_error,
        #[cfg(unix)]
        read_checks_permissions_against_the_content,
        generates_agent_keys_in_the_agent_formats,
        private_key_reads_only_unencrypted_rsa_private_keys,
        writes_a_key_pair_that_reads_back,
    );
}
