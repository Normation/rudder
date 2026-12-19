// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The cryptographic primitives the crate is built on, behind one trait: [`Backend`].
//!
//! A backend only computes: it parses and writes keys, certificates and CMS signatures,
//! hashes and signs. Everything that decides what is acceptable stays in the crate, the
//! same for every backend: one PEM block per file, the RSA minimum size, file
//! permissions, the agent's files, the S/MIME framing of reports. A backend is a type
//! without values, chosen at compile time: `agent::check::<OpenSsl>(&files)`.
//!
//! Two are provided, each behind the Cargo feature of the same name:
//!
//! - [`OpenSsl`] (default): the system OpenSSL, as the agent's shell scripts use it.
//! - [`RustCrypto`]: pure Rust, from the RustCrypto crates, for builds without OpenSSL.

#[cfg(not(any(feature = "openssl", feature = "rustcrypto")))]
compile_error!("rudder_crypto needs a backend: enable the `openssl` or the `rustcrypto` feature");

#[cfg(feature = "openssl")]
mod openssl;
#[cfg(feature = "rustcrypto")]
mod rustcrypto;

use std::fmt;

use anyhow::Result;
use zeroize::Zeroizing;

#[cfg(feature = "openssl")]
pub use self::openssl::OpenSsl;
#[cfg(feature = "rustcrypto")]
pub use self::rustcrypto::RustCrypto;

/// The backend of a build that does not need to choose: [`OpenSsl`] when its feature is
/// enabled, [`RustCrypto`] otherwise.
#[cfg(feature = "openssl")]
pub type DefaultBackend = OpenSsl;
/// The backend of a build that does not need to choose: [`OpenSsl`] when its feature is
/// enabled, [`RustCrypto`] otherwise.
#[cfg(all(feature = "rustcrypto", not(feature = "openssl")))]
pub type DefaultBackend = RustCrypto;

/// The primitives of a cryptographic library.
///
/// Inputs have been checked by the crate before they get here: a PEM argument holds
/// exactly one block, starting on its first byte, with a label the function accepts.
/// What comes out is checked by the crate too: a backend reports the size of a key, it
/// does not decide whether it is enough.
pub trait Backend: Sized + 'static {
    /// An RSA private key, in memory.
    type RsaPrivateKey: Send + Sync;
    /// A parsed X.509 certificate.
    type Certificate: Clone + fmt::Debug + Send + Sync;

    /// SHA-256.
    fn sha256(data: &[u8]) -> [u8; 32];

    /// MD5 of the concatenation of `parts`, or `None` where MD5 is not available (the
    /// OpenSSL FIPS provider). Only used to name keys as CFEngine does.
    fn md5(parts: &[&[u8]]) -> Option<[u8; 16]>;

    /// A new RSA key of `bits` bits, with exponent 65537, from a CSPRNG.
    fn generate_rsa_key(bits: u32) -> Result<Self::RsaPrivateKey>;

    /// A public key, labelled `RSA PUBLIC KEY` (PKCS#1) or `PUBLIC KEY` (SPKI, of any
    /// algorithm).
    fn public_key_from_pem(pem: &[u8]) -> Result<PublicKey>;

    /// A private key, labelled `RSA PRIVATE KEY` (PKCS#1, possibly encrypted the
    /// traditional OpenSSL way), `PRIVATE KEY` (PKCS#8) or `ENCRYPTED PRIVATE KEY`
    /// (encrypted PKCS#8).
    fn private_key_from_pem(pem: &[u8]) -> Result<PrivateKeyPem<Self::RsaPrivateKey>>;

    /// An encrypted private key, decrypted with `passphrase`: an error for the wrong
    /// one. The encryptions to support are those agents have written: traditional
    /// OpenSSL PEM encryption with DES-EDE3-CBC or AES-CBC, and PKCS#8 with PBES2.
    fn decrypt_private_key_pem(
        pem: &[u8],
        passphrase: &[u8],
    ) -> Result<PrivateKey<Self::RsaPrivateKey>>;

    fn rsa_public_key(key: &Self::RsaPrivateKey) -> Result<PublicKey>;

    /// PKCS#1 `RSA PRIVATE KEY`, unencrypted, with LF line endings.
    fn rsa_private_key_to_pem(key: &Self::RsaPrivateKey) -> Result<Zeroizing<Vec<u8>>>;

    /// PKCS#1 `RSA PUBLIC KEY`, with LF line endings.
    fn rsa_public_key_to_pem(key: &Self::RsaPrivateKey) -> Result<Vec<u8>>;

    /// A certificate, labelled `CERTIFICATE`.
    fn certificate_from_pem(pem: &[u8]) -> Result<Self::Certificate>;

    fn certificate_to_pem(certificate: &Self::Certificate) -> Result<Vec<u8>>;

    fn certificate_public_key(certificate: &Self::Certificate) -> Result<PublicKey>;

    /// The values of every `UID` attribute of the subject, in order.
    fn certificate_subject_uids(certificate: &Self::Certificate) -> Result<Vec<String>>;

    /// The certificate `agent check` makes, self-signed by `key` with SHA-256 and RSA
    /// PKCS#1 v1.5:
    ///
    /// - X.509 v3, a random positive serial number of up to 20 bytes;
    /// - subject and issuer `UID=<node_id>`, as a UTF8String;
    /// - valid from now for [`AGENT_CERTIFICATE_VALIDITY_DAYS`];
    /// - in this order, none critical: basicConstraints `CA:TRUE`,
    ///   subjectKeyIdentifier (SHA-1 of the public key bits), authorityKeyIdentifier
    ///   (that key identifier, the issuer name and the serial number), keyUsage
    ///   digitalSignature, keyEncipherment, dataEncipherment, keyAgreement and
    ///   keyCertSign.
    fn create_agent_certificate(
        key: &Self::RsaPrivateKey,
        node_id: &str,
    ) -> Result<Self::Certificate>;

    /// A CMS SignedData over `content`, detached (`content` is not in it), in DER:
    /// SHA-256, RSA PKCS#1 v1.5, signed attributes (at least content type, signing time
    /// and message digest), the signer identified by the issuer and serial number of
    /// `certificate`, no certificates. `content` is signed as is.
    fn sign_detached(
        content: &[u8],
        key: &Self::RsaPrivateKey,
        certificate: &Self::Certificate,
    ) -> Result<Vec<u8>>;

    /// Verifies a detached CMS SignedData (`signature`, in DER) over `content`, taken
    /// as is. Every signer must be one of `signers`, identified by issuer and serial
    /// number or by subjectKeyIdentifier, and its signature must verify. Certificates
    /// in the signature are ignored, and signer certificates are not verified as a
    /// chain: the caller pins them.
    fn verify_detached(
        signature: &[u8],
        content: &[u8],
        signers: &[Self::Certificate],
    ) -> Result<()>;
}

/// How long the agent certificate is valid, as `openssl req -days 3650` makes it.
pub const AGENT_CERTIFICATE_VALIDITY_DAYS: u32 = 3650;

/// A public key, as a backend hands it over: what the crate needs for its checks and
/// digests, whatever the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKey {
    /// The DER `SubjectPublicKeyInfo`.
    pub spki_der: Vec<u8>,
    pub algorithm: KeyAlgorithm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAlgorithm {
    /// Big-endian, without leading zero bytes.
    Rsa {
        modulus: Vec<u8>,
        public_exponent: Vec<u8>,
    },
    /// Any other algorithm, named for error messages.
    Other(String),
}

impl PublicKey {
    /// Whether both are the same key: an RSA key is its modulus and exponent, however
    /// its `SubjectPublicKeyInfo` was encoded.
    pub(crate) fn same_key(&self, other: &Self) -> bool {
        match (&self.algorithm, &other.algorithm) {
            (KeyAlgorithm::Rsa { .. }, KeyAlgorithm::Rsa { .. }) => {
                self.algorithm == other.algorithm
            }
            _ => self.spki_der == other.spki_der,
        }
    }
}

/// A private key read from a PEM file.
pub enum PrivateKeyPem<K> {
    Clear(PrivateKey<K>),
    /// Encrypted with a passphrase: nothing more can be read without it. An encrypted
    /// PKCS#8 file does not even tell its algorithm.
    Encrypted,
}

/// An unencrypted private key.
pub enum PrivateKey<K> {
    Rsa(K),
    /// Any other algorithm, named for error messages.
    Other(String),
}
