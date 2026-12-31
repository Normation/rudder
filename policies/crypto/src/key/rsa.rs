// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! RSA keys: reading, creating and writing key pairs.

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    fmt,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};

use anyhow::{Context, Error, Result, bail};
use openssl::{
    error::ErrorStack,
    hash::{Hasher, MessageDigest},
    nid::Nid,
    pkey::{HasPublic, Id, PKey, Private, Public},
    rsa::{Rsa, RsaRef},
};
use zeroize::Zeroizing;

use crate::key::PublicKeyHash;

/// Size of an RSA key: the length of its modulus, never below [`Self::MINIMUM`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RsaKeySize(u32);

impl RsaKeySize {
    /// Smallest key accepted anywhere: the size of keys created before Rudder 4.3. Moving
    /// it to 3072 is left for a major release (`docs/security/cryptography.md`, *Key size*).
    pub const MINIMUM: Self = Self(2048);

    /// Size of the keys we create.
    pub const DEFAULT: Self = Self(4096);

    /// The size of an RSA key, which must be at least [`Self::MINIMUM`]: the one check
    /// every key read or loaded by this crate goes through.
    fn of<T: HasPublic>(key: &RsaRef<T>) -> Result<Self> {
        let bits = u32::try_from(key.n().num_bits())?;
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
    /// `None` when OpenSSL cannot compute MD5, as with its FIPS provider: the digest is
    /// only needed to talk to CFEngine, so it must not prevent reading the key.
    fn of<T: HasPublic>(key: &RsaRef<T>) -> Option<Self> {
        let mut hasher = Hasher::new(MessageDigest::md5()).ok()?;
        hasher.update(&key.n().to_vec()).ok()?;
        hasher.update(&key.e().to_vec()).ok()?;
        let digest = hasher.finish().ok()?;
        Some(Self(
            digest[..]
                .try_into()
                .expect("an MD5 digest is 16 bytes long"),
        ))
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
    fn of<T: HasPublic>(key: &RsaRef<T>) -> Result<Self> {
        Ok(Self {
            size: RsaKeySize::of(key)?,
            public_key_hash: PublicKeyHash::of_spki(&key.public_key_to_der()?),
            cfengine_digest: CfengineKeyDigest::of(key),
        })
    }
}

/// An RSA public key.
#[derive(Debug)]
pub struct RsaPublicKey(Rsa<Public>);

impl RsaPublicKey {
    pub fn read(path: &Path) -> Result<Self> {
        Self::from_pem(&read_key_file(path)?)
            .with_context(|| format!("parsing public key file '{}'", path.display()))
    }

    /// Accepts `RSA PUBLIC KEY` (written by CFEngine) and `PUBLIC KEY`.
    pub fn from_pem(pem: &[u8]) -> Result<Self> {
        // Not `PKey::public_key_from_pem`: given an encrypted private key, it asks for its
        // passphrase on the terminal.
        let key = Rsa::public_key_from_pem(pem)
            .or_else(|_| Rsa::public_key_from_pem_pkcs1(pem))
            .context("expected an RSA public key")?;
        RsaKeySize::of(&key)?;
        Ok(Self(key))
    }

    pub fn info(&self) -> Result<RsaKeyInfo> {
        RsaKeyInfo::of(&self.0)
    }

    /// PKCS#1 `RSA PUBLIC KEY` (`openssl rsa -RSAPublicKey_out`), the format CFEngine reads.
    pub fn to_pem(&self) -> Result<Vec<u8>> {
        Ok(self.0.public_key_to_pem_pkcs1()?)
    }

    /// Writes the key to a file, replacing an existing one.
    pub fn write(&self, path: &Path) -> Result<()> {
        fs::write(path, self.to_pem()?)
            .with_context(|| format!("writing public key file '{}'", path.display()))
    }
}

/// The constant passphrases private keys have been encrypted with. Every installation used
/// the same ones, so they protected nothing: keys are now stored unencrypted.
const LEGACY_PASSPHRASES: [&[u8]; 2] = [
    // On Linux, inherited from CFEngine.
    b"Cfengine passphrase",
    // On Windows (`openssl genrsa -aes256`).
    b"Rudder-dsc passphrase",
];

/// An RSA private key held in memory, to create a key pair and its certificate.
///
/// The key is only ever written as PEM, by [`Self::to_pem`] or [`Self::write`]: no `Debug`
/// or `Display` shows it.
pub struct RsaPrivateKey(Rsa<Private>);

impl fmt::Debug for RsaPrivateKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RsaPrivateKey(..)")
    }
}

impl RsaPrivateKey {
    /// Creates a key of [`RsaKeySize::DEFAULT`] bits.
    pub fn generate() -> Result<Self> {
        Ok(Self(Rsa::generate(RsaKeySize::DEFAULT.bits())?))
    }

    /// Reads a private key, which must not be encrypted: see
    /// [`Self::remove_legacy_passphrase`].
    pub fn read(path: &Path) -> Result<Self> {
        Self::from_pem(&read_key_file(path)?)
            .with_context(|| format!("parsing key file '{}'", path.display()))
    }

    /// Accepts `RSA PRIVATE KEY` (written by CFEngine) and `PRIVATE KEY`, unencrypted.
    pub fn from_pem(pem: &[u8]) -> Result<Self> {
        // Without a callback, OpenSSL would ask for the passphrase of an encrypted key on
        // the terminal.
        let key = PKey::private_key_from_pem_callback(pem, |_| Err(ErrorStack::get()))
            .context("expected an unencrypted private key")?;
        Ok(Self(checked(key)?))
    }

    /// Rewrites without its passphrase a private key encrypted with one of the constant
    /// ones Rudder used, and leaves an unencrypted key untouched. To call before anything
    /// else, as the rest of the crate refuses encrypted keys.
    ///
    /// The new file is written next to the old one, then renamed over it: a failed write
    /// leaves the old key in place.
    pub fn remove_legacy_passphrase(path: &Path) -> Result<()> {
        let pem = read_key_file(path)?;
        let Err(error) = Self::from_pem(&pem) else {
            return Ok(());
        };
        let key = Self::decrypt_legacy(&pem, error)
            .with_context(|| format!("removing the passphrase of '{}'", path.display()))?;
        let unencrypted = path.with_added_extension("unenc");
        key.write(&unencrypted)?;
        fs::rename(&unencrypted, path)
            .with_context(|| format!("replacing key file '{}'", path.display()))
    }

    /// Fails with `error`, why the key cannot be read as is, when no passphrase works.
    fn decrypt_legacy(pem: &[u8], error: Error) -> Result<Self> {
        for passphrase in LEGACY_PASSPHRASES {
            if let Ok(key) = PKey::private_key_from_pem_passphrase(pem, passphrase) {
                return Ok(Self(checked(key)?));
            }
        }
        Err(error.context("not a private key encrypted with a known legacy passphrase"))
    }

    pub fn info(&self) -> Result<RsaKeyInfo> {
        RsaKeyInfo::of(&self.0)
    }

    pub fn public_key(&self) -> Result<RsaPublicKey> {
        let (modulus, exponent) = (self.0.n().to_owned()?, self.0.e().to_owned()?);
        Ok(RsaPublicKey(Rsa::from_public_components(
            modulus, exponent,
        )?))
    }

    /// PKCS#1 `RSA PRIVATE KEY`, unencrypted.
    pub fn to_pem(&self) -> Result<Zeroizing<Vec<u8>>> {
        Ok(Zeroizing::new(self.0.private_key_to_pem()?))
    }

    /// Writes the key to a new file, with mode `0600` on Unix. An existing file is never
    /// replaced: it may be the only copy of a key.
    pub fn write(&self, path: &Path) -> Result<()> {
        let pem = self.to_pem()?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        options
            .open(path)
            .and_then(|mut file| file.write_all(&pem))
            .with_context(|| format!("creating key file '{}'", path.display()))
    }

    pub(crate) fn to_pkey(&self) -> Result<PKey<Private>> {
        Ok(PKey::from_rsa(self.0.clone())?)
    }
}

/// Cleared when dropped, as it may hold a private key.
fn read_key_file(path: &Path) -> Result<Zeroizing<Vec<u8>>> {
    fs::read(path)
        .map(Zeroizing::new)
        .with_context(|| format!("reading key file '{}'", path.display()))
}

/// An RSA key of at least [`RsaKeySize::MINIMUM`].
pub(crate) fn checked<T: HasPublic>(key: PKey<T>) -> Result<Rsa<T>> {
    if key.id() != Id::RSA {
        let algorithm = Nid::from_raw(key.id().as_raw())
            .short_name()
            .unwrap_or("unknown");
        bail!("expected an RSA key, found a key of type {algorithm}");
    }
    let key = key.rsa()?;
    RsaKeySize::of(&key)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use openssl::{
        ec::{EcGroup, EcKey},
        hash::hash,
        symm::Cipher,
    };
    use pretty_assertions::assert_eq;

    use super::*;

    /// Generated with `openssl genrsa -traditional 2048` then `openssl rsa -RSAPublicKey_out`,
    /// the format CFEngine writes.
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

    #[test]
    fn refuses_keys_below_the_minimum_size() {
        let rsa = WEAK_KEY.rsa().unwrap();
        let assert_too_small = |err: Error| {
            let err = err.to_string();
            assert!(err.contains("2047 bits long, below the minimum"), "{err}");
        };
        for pem in [
            rsa.public_key_to_pem_pkcs1().unwrap(),
            WEAK_KEY.public_key_to_pem().unwrap(),
        ] {
            assert_too_small(RsaPublicKey::from_pem(&pem).unwrap_err());
        }
        for pem in [
            rsa.private_key_to_pem().unwrap(),
            WEAK_KEY.private_key_to_pem_pkcs8().unwrap(),
        ] {
            assert_too_small(RsaPrivateKey::from_pem(&pem).unwrap_err());
        }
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
            public_key_hash: PublicKeyHash::of_spki(&KEY.public_key_to_der().unwrap()),
            cfengine_digest: Some(CfengineKeyDigest(digest[..].try_into().unwrap())),
        }
    }

    #[test]
    fn digests_match_the_webapp() {
        let key = RsaPublicKey::from_pem(WEBAPP_SPKI_PUBLIC.as_bytes()).unwrap();
        let info = key.info().unwrap();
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

    #[test]
    fn hash_matches_the_openssl_cli_pin() {
        let key = RsaPublicKey::from_pem(CLI_PKCS1_PUBLIC.as_bytes()).unwrap();
        let info = key.info().unwrap();
        assert_eq!(info.size.bits(), 2048);
        assert_eq!(info.public_key_hash.to_string(), CLI_PIN);
    }

    #[test]
    fn reads_public_keys() {
        let rsa = KEY.rsa().unwrap();
        for pem in [
            rsa.public_key_to_pem_pkcs1().unwrap(),
            KEY.public_key_to_pem().unwrap(),
        ] {
            assert_eq!(
                RsaPublicKey::from_pem(&pem).unwrap().info().unwrap(),
                expected_info()
            );
            assert!(RsaPrivateKey::from_pem(&pem).is_err());
        }
    }

    #[test]
    fn reads_private_keys() {
        for pem in [
            KEY.rsa().unwrap().private_key_to_pem().unwrap(),
            KEY.private_key_to_pem_pkcs8().unwrap(),
        ] {
            let key = RsaPrivateKey::from_pem(&pem).unwrap();
            assert_eq!(key.info().unwrap(), expected_info());
            assert_eq!(key.public_key().unwrap().info().unwrap(), expected_info());
            assert_eq!(format!("{key:?}"), "RsaPrivateKey(..)");
            assert!(RsaPublicKey::from_pem(&pem).is_err());
        }
    }

    /// `KEY` in the legacy formats: CFEngine's encrypted PKCS#1, and what `openssl genrsa
    /// -aes256` writes on Windows (PKCS#1 with AES before OpenSSL 3, then PKCS#8).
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

    #[test]
    fn rejects_encrypted_private_keys() {
        for pem in encrypted(b"Cfengine passphrase") {
            let err = RsaPrivateKey::from_pem(&pem).unwrap_err().to_string();
            assert_eq!(err, "expected an unencrypted private key");
        }
    }

    #[test]
    fn removes_legacy_passphrases() {
        for pem in LEGACY_PASSPHRASES.into_iter().flat_map(encrypted) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("key.priv");
            fs::write(&path, &pem).unwrap();
            RsaPrivateKey::remove_legacy_passphrase(&path).unwrap();
            assert_eq!(
                RsaPrivateKey::read(&path).unwrap().info().unwrap(),
                expected_info()
            );
            // No temporary file is left.
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn passphrase_removal_leaves_other_files_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key.priv");

        let clear = KEY.private_key_to_pem_pkcs8().unwrap();
        fs::write(&path, &clear).unwrap();
        RsaPrivateKey::remove_legacy_passphrase(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), clear);

        let weak = WEAK_KEY
            .private_key_to_pem_pkcs8_passphrase(Cipher::aes_256_cbc(), b"Cfengine passphrase")
            .unwrap();
        let [unknown_pkcs1, _, unknown_pkcs8] = encrypted(b"another passphrase");
        for (pem, expected) in [
            (unknown_pkcs1, "known legacy passphrase"),
            (unknown_pkcs8, "known legacy passphrase"),
            (
                KEY.public_key_to_pem().unwrap(),
                "expected an unencrypted private key",
            ),
            (weak, "below the minimum"),
        ] {
            fs::write(&path, &pem).unwrap();
            let err = format!(
                "{:#}",
                RsaPrivateKey::remove_legacy_passphrase(&path).unwrap_err()
            );
            assert!(err.contains(expected), "{err}");
            assert_eq!(fs::read(&path).unwrap(), pem);
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_other_algorithms() {
        let ec =
            EcKey::generate(&EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap()).unwrap();
        let ec = PKey::from_ec_key(ec).unwrap();
        for err in [
            RsaPrivateKey::from_pem(&ec.private_key_to_pem_pkcs8().unwrap()).unwrap_err(),
            RsaPublicKey::from_pem(&ec.public_key_to_pem().unwrap()).unwrap_err(),
        ] {
            let err = err.to_string();
            assert!(err.starts_with("expected an RSA"), "{err}");
        }
    }

    #[test]
    fn rejects_what_is_not_a_pem_key() {
        for pem in [
            &b""[..],
            b"garbage",
            b"\n-----BEGIN RSA PUBLIC KEY-----\n",
            b"-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n",
            b"-----BEGIN RSA PRIVATE KEY-----\nnot base64\n-----END RSA PRIVATE KEY-----\n",
        ] {
            assert!(RsaPublicKey::from_pem(pem).is_err());
            assert!(RsaPrivateKey::from_pem(pem).is_err());
        }
    }

    #[test]
    fn read_names_the_file_on_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key.pub");
        for err in [
            RsaPublicKey::read(&path).unwrap_err(),
            RsaPrivateKey::read(&path).unwrap_err(),
        ] {
            let err = format!("{err:#}");
            assert!(err.contains("key.pub"), "{err}");
        }
    }

    #[test]
    fn generates_keys_in_pkcs1() {
        let key = RsaPrivateKey::generate().unwrap();
        let info = key.info().unwrap();
        assert_eq!(info.size, RsaKeySize::DEFAULT);

        let private = key.to_pem().unwrap();
        assert!(private.starts_with(b"-----BEGIN RSA PRIVATE KEY-----\n"));
        assert_eq!(
            RsaPrivateKey::from_pem(&private).unwrap().info().unwrap(),
            info
        );
        let public = key.public_key().unwrap().to_pem().unwrap();
        assert!(public.starts_with(b"-----BEGIN RSA PUBLIC KEY-----\n"));
        assert_eq!(
            RsaPublicKey::from_pem(&public).unwrap().info().unwrap(),
            info
        );
    }

    #[test]
    fn writes_a_key_pair_that_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("key.priv");
        let public = dir.path().join("key.pub");
        let key = RsaPrivateKey::from_pem(&KEY.private_key_to_pem_pkcs8().unwrap()).unwrap();
        key.write(&private).unwrap();
        key.public_key().unwrap().write(&public).unwrap();

        assert_eq!(
            RsaPublicKey::read(&public).unwrap().info().unwrap(),
            expected_info()
        );
        assert_eq!(
            RsaPrivateKey::read(&private).unwrap().info().unwrap(),
            expected_info()
        );
        // An existing key is never replaced.
        assert!(key.write(&private).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn private_keys_are_only_accessible_by_their_owner() {
        use std::os::unix::fs::PermissionsExt;

        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key.priv");
        let key = RsaPrivateKey::from_pem(&KEY.private_key_to_pem_pkcs8().unwrap()).unwrap();
        key.write(&path).unwrap();
        assert_eq!(mode(&path), 0o600);

        // Removing the passphrase does not keep the mode of the old file.
        fs::write(&path, &encrypted(b"Cfengine passphrase")[0]).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        RsaPrivateKey::remove_legacy_passphrase(&path).unwrap();
        assert_eq!(mode(&path), 0o600);
    }
}
