// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The pure Rust backend, built on the RustCrypto crates: for builds that cannot link
//! OpenSSL. What it writes is checked against OpenSSL in the tests.

mod certificate;
mod cms;
mod legacy_pem;

use anyhow::{Context, Result, bail};
use const_oid::db::DB;
use der::{
    Decode, Encode,
    asn1::{AnyRef, BitStringRef, ObjectIdentifier},
    pem::LineEnding,
};
use md5::Md5;
use pkcs1::{DecodeRsaPrivateKey, EncodeRsaPrivateKey, EncodeRsaPublicKey, RsaPublicKeyRef};
use pkcs8::{EncryptedPrivateKeyInfoRef, PrivateKeyInfoRef};
use rsa::traits::PublicKeyParts;
use sha2::{Digest, Sha256};
use spki::{AlgorithmIdentifierRef, EncodePublicKey, SubjectPublicKeyInfoRef};
use x509_cert::Certificate;
use zeroize::Zeroizing;

use super::{Backend, KeyAlgorithm, PrivateKey, PrivateKeyPem, PublicKey};
use crate::pem;

const RSA_ENCRYPTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");

/// The RustCrypto crates: `rsa`, `x509-cert`, `der`, `pkcs1`, `pkcs8`, `sha2`, `md-5`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustCrypto {}

impl Backend for RustCrypto {
    type RsaPrivateKey = rsa::PrivateKey;
    type Certificate = Certificate;

    fn sha256(data: &[u8]) -> [u8; 32] {
        Sha256::digest(data).into()
    }

    fn md5(parts: &[&[u8]]) -> Option<[u8; 16]> {
        let mut hasher = Md5::new();
        for part in parts {
            hasher.update(part);
        }
        Some(hasher.finalize().into())
    }

    fn generate_rsa_key(bits: u32) -> Result<Self::RsaPrivateKey> {
        let bits = usize::try_from(bits)?;
        Ok(rsa::PrivateKey::new(&mut getrandom::SysRng, bits)?)
    }

    fn public_key_from_pem(pem: &[u8]) -> Result<PublicKey> {
        let (label, der) = decode_pem(pem)?;
        match label {
            "RSA PUBLIC KEY" => {
                let spki = SubjectPublicKeyInfoRef {
                    algorithm: AlgorithmIdentifierRef {
                        oid: RSA_ENCRYPTION,
                        parameters: Some(AnyRef::NULL),
                    },
                    subject_public_key: BitStringRef::from_bytes(&der)?,
                };
                public_key(&spki.to_der()?)
            }
            "PUBLIC KEY" => public_key(&der),
            other => bail!("unsupported PEM type '{other}'"),
        }
    }

    fn private_key_from_pem(pem: &[u8]) -> Result<PrivateKeyPem<Self::RsaPrivateKey>> {
        match pem::single_label(pem)? {
            b"ENCRYPTED PRIVATE KEY" => return Ok(PrivateKeyPem::Encrypted),
            b"RSA PRIVATE KEY" if legacy_pem::is_encrypted(pem) => {
                return Ok(PrivateKeyPem::Encrypted);
            }
            _ => {}
        }
        let (label, der) = decode_pem(pem)?;
        let der = Zeroizing::new(der);
        Ok(PrivateKeyPem::Clear(match label {
            "RSA PRIVATE KEY" => PrivateKey::Rsa(rsa::PrivateKey::from_pkcs1_der(&der)?),
            "PRIVATE KEY" => from_pkcs8(&der)?,
            other => bail!("unsupported PEM type '{other}'"),
        }))
    }

    fn decrypt_private_key_pem(
        pem: &[u8],
        passphrase: &[u8],
    ) -> Result<PrivateKey<Self::RsaPrivateKey>> {
        if pem::single_label(pem)? == b"RSA PRIVATE KEY" {
            let der = legacy_pem::decrypt(pem, passphrase)?;
            return Ok(PrivateKey::Rsa(rsa::PrivateKey::from_pkcs1_der(&der)?));
        }
        let (label, der) = decode_pem(pem)?;
        if label != "ENCRYPTED PRIVATE KEY" {
            bail!("unsupported PEM type '{label}' for an encrypted key");
        }
        let decrypted = EncryptedPrivateKeyInfoRef::from_der(&der)?
            .decrypt(passphrase)
            .context("decrypting the key")?;
        from_pkcs8(decrypted.as_bytes())
    }

    fn rsa_public_key(key: &Self::RsaPrivateKey) -> Result<PublicKey> {
        Ok(PublicKey {
            spki_der: key.to_public_key().to_public_key_der()?.into_vec(),
            algorithm: KeyAlgorithm::Rsa {
                modulus: key.n_bytes().into_vec(),
                public_exponent: key.e_bytes().into_vec(),
            },
        })
    }

    fn rsa_private_key_to_pem(key: &Self::RsaPrivateKey) -> Result<Zeroizing<Vec<u8>>> {
        let pem = key.to_pkcs1_pem(LineEnding::LF)?;
        Ok(Zeroizing::new(pem.as_bytes().to_vec()))
    }

    fn rsa_public_key_to_pem(key: &Self::RsaPrivateKey) -> Result<Vec<u8>> {
        Ok(key
            .to_public_key()
            .to_pkcs1_pem(LineEnding::LF)?
            .into_bytes())
    }

    fn certificate_from_pem(pem: &[u8]) -> Result<Self::Certificate> {
        let (label, der) = decode_pem(pem)?;
        if label != "CERTIFICATE" {
            bail!("expected a certificate, found PEM type '{label}'");
        }
        Ok(Certificate::from_der(&der)?)
    }

    fn certificate_to_pem(certificate: &Self::Certificate) -> Result<Vec<u8>> {
        use der::EncodePem;
        Ok(certificate.to_pem(LineEnding::LF)?.into_bytes())
    }

    fn certificate_public_key(certificate: &Self::Certificate) -> Result<PublicKey> {
        public_key(
            &certificate
                .tbs_certificate()
                .subject_public_key_info()
                .to_der()?,
        )
    }

    fn certificate_subject_uids(certificate: &Self::Certificate) -> Result<Vec<String>> {
        certificate::subject_uids(certificate)
    }

    fn create_agent_certificate(
        key: &Self::RsaPrivateKey,
        node_id: &str,
    ) -> Result<Self::Certificate> {
        certificate::create_agent_certificate(key, node_id)
    }

    fn sign_detached(
        content: &[u8],
        key: &Self::RsaPrivateKey,
        certificate: &Self::Certificate,
    ) -> Result<Vec<u8>> {
        cms::sign_detached(content, key, certificate)
    }

    fn verify_detached(
        signature: &[u8],
        content: &[u8],
        signers: &[Self::Certificate],
    ) -> Result<()> {
        cms::verify_detached(signature, content, signers)
    }
}

/// The label and content of the only PEM block of `pem` (RFC 7468, strict: no headers).
fn decode_pem(pem: &[u8]) -> Result<(&str, Vec<u8>)> {
    Ok(pem_rfc7468::decode_vec(pem)?)
}

fn from_pkcs8(der: &[u8]) -> Result<PrivateKey<rsa::PrivateKey>> {
    let info = PrivateKeyInfoRef::from_der(der)?;
    if info.algorithm.oid != RSA_ENCRYPTION {
        return Ok(PrivateKey::Other(algorithm_name(info.algorithm.oid)));
    }
    Ok(PrivateKey::Rsa(rsa::PrivateKey::from_pkcs1_der(
        info.private_key.as_bytes(),
    )?))
}

/// A public key from its DER `SubjectPublicKeyInfo`. An RSA key is only parsed, so
/// that its size is checked by the crate, with the crate's message.
fn public_key(spki_der: &[u8]) -> Result<PublicKey> {
    let spki = SubjectPublicKeyInfoRef::from_der(spki_der)?;
    let algorithm = if spki.algorithm.oid == RSA_ENCRYPTION {
        let key = RsaPublicKeyRef::from_der(
            spki.subject_public_key
                .as_bytes()
                .context("the public key is not a whole number of bytes")?,
        )?;
        KeyAlgorithm::Rsa {
            modulus: key.modulus.as_bytes().to_vec(),
            public_exponent: key.public_exponent.as_bytes().to_vec(),
        }
    } else {
        KeyAlgorithm::Other(algorithm_name(spki.algorithm.oid))
    };
    Ok(PublicKey {
        spki_der: spki_der.to_vec(),
        algorithm,
    })
}

fn algorithm_name(oid: ObjectIdentifier) -> String {
    DB.by_oid(&oid)
        .map_or_else(|| oid.to_string(), str::to_string)
}
