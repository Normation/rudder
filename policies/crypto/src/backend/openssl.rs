// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The OpenSSL backend: the library the agent's shell scripts call through the
//! `openssl` command, so what it writes is what they write.

use anyhow::{Result, bail};
use openssl::{
    asn1::Asn1Time,
    bn::{BigNum, MsbOption},
    cms::{CMSOptions, CmsContentInfo},
    error::ErrorStack,
    hash::{Hasher, MessageDigest},
    nid::Nid,
    pkcs7::{Pkcs7, Pkcs7Flags},
    pkey::{HasPublic, Id, PKey, PKeyRef, Private},
    rsa::Rsa,
    sha::sha256,
    stack::Stack,
    x509::{
        X509, X509NameBuilder,
        extension::{AuthorityKeyIdentifier, BasicConstraints, KeyUsage, SubjectKeyIdentifier},
        store::X509StoreBuilder,
    },
};
use zeroize::Zeroizing;

use super::{
    AGENT_CERTIFICATE_VALIDITY_DAYS, Backend, KeyAlgorithm, PrivateKey, PrivateKeyPem, PublicKey,
};
use crate::pem;

/// The system OpenSSL, through the `openssl` crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenSsl {}

impl Backend for OpenSsl {
    /// Always RSA: other algorithms are refused when parsing.
    type RsaPrivateKey = PKey<Private>;
    type Certificate = X509;

    fn sha256(data: &[u8]) -> [u8; 32] {
        sha256(data)
    }

    fn md5(parts: &[&[u8]]) -> Option<[u8; 16]> {
        // Fails with the FIPS provider, among others.
        let mut hasher = Hasher::new(MessageDigest::md5()).ok()?;
        for part in parts {
            hasher.update(part).ok()?;
        }
        let digest = hasher.finish().ok()?;
        Some(
            digest[..]
                .try_into()
                .expect("an MD5 digest is 16 bytes long"),
        )
    }

    fn generate_rsa_key(bits: u32) -> Result<Self::RsaPrivateKey> {
        Ok(PKey::from_rsa(Rsa::generate(bits)?)?)
    }

    fn public_key_from_pem(pem: &[u8]) -> Result<PublicKey> {
        match pem::single_label(pem)? {
            b"RSA PUBLIC KEY" => {
                public_key(&*PKey::from_rsa(Rsa::public_key_from_pem_pkcs1(pem)?)?)
            }
            _ => public_key(&*PKey::public_key_from_pem(pem)?),
        }
    }

    fn private_key_from_pem(pem: &[u8]) -> Result<PrivateKeyPem<Self::RsaPrivateKey>> {
        // Without an explicit callback, OpenSSL asks for the passphrase of an encrypted
        // key on the terminal. Refusing it fails the parse, and the fact that it was
        // asked for is OpenSSL's own answer to "is this encrypted?".
        let mut passphrase_requested = false;
        let parsed = PKey::private_key_from_pem_callback(pem, |_| {
            passphrase_requested = true;
            Err(ErrorStack::get())
        });
        match parsed {
            Ok(key) => Ok(PrivateKeyPem::Clear(rsa_only(key))),
            Err(_) if passphrase_requested => Ok(PrivateKeyPem::Encrypted),
            Err(e) => Err(e.into()),
        }
    }

    fn decrypt_private_key_pem(
        pem: &[u8],
        passphrase: &[u8],
    ) -> Result<PrivateKey<Self::RsaPrivateKey>> {
        Ok(rsa_only(PKey::private_key_from_pem_passphrase(
            pem, passphrase,
        )?))
    }

    fn rsa_public_key(key: &Self::RsaPrivateKey) -> Result<PublicKey> {
        public_key(key)
    }

    fn rsa_private_key_to_pem(key: &Self::RsaPrivateKey) -> Result<Zeroizing<Vec<u8>>> {
        Ok(Zeroizing::new(key.rsa()?.private_key_to_pem()?))
    }

    fn rsa_public_key_to_pem(key: &Self::RsaPrivateKey) -> Result<Vec<u8>> {
        Ok(key.rsa()?.public_key_to_pem_pkcs1()?)
    }

    fn certificate_from_pem(pem: &[u8]) -> Result<Self::Certificate> {
        Ok(X509::from_pem(pem)?)
    }

    fn certificate_to_pem(certificate: &Self::Certificate) -> Result<Vec<u8>> {
        Ok(certificate.to_pem()?)
    }

    fn certificate_public_key(certificate: &Self::Certificate) -> Result<PublicKey> {
        public_key(&*certificate.public_key()?)
    }

    fn certificate_subject_uids(certificate: &Self::Certificate) -> Result<Vec<String>> {
        certificate
            .subject_name()
            .entries_by_nid(Nid::USERID)
            .map(|uid| Ok(uid.data().to_string()?))
            .collect()
    }

    fn create_agent_certificate(
        key: &Self::RsaPrivateKey,
        node_id: &str,
    ) -> Result<Self::Certificate> {
        let mut name = X509NameBuilder::new()?;
        name.append_entry_by_nid(Nid::USERID, node_id)?;
        let name = name.build();

        // What `openssl req -x509` draws: 159 bits keeps the DER integer positive in 20
        // bytes.
        let mut serial = BigNum::new()?;
        serial.rand(159, MsbOption::MAYBE_ZERO, false)?;

        let mut builder = X509::builder()?;
        // X.509 v3, needed for extensions
        builder.set_version(2)?;
        builder.set_serial_number(&*serial.to_asn1_integer()?)?;
        builder.set_subject_name(&name)?;
        builder.set_issuer_name(&name)?;
        builder.set_pubkey(key)?;
        builder.set_not_before(&*Asn1Time::days_from_now(0)?)?;
        builder.set_not_after(&*Asn1Time::days_from_now(AGENT_CERTIFICATE_VALIDITY_DAYS)?)?;
        // In the order of `openssl-agent.cnf`, so the result reads the same as the
        // agent's. The authority key identifier of a self-signed certificate is built from
        // its own subject key identifier, issuer and serial, so they must be set first.
        builder.append_extension(BasicConstraints::new().ca().build()?)?;
        let ski = SubjectKeyIdentifier::new().build(&builder.x509v3_context(None, None))?;
        builder.append_extension(ski)?;
        let aki = AuthorityKeyIdentifier::new()
            .keyid(true)
            .issuer(true)
            .build(&builder.x509v3_context(None, None))?;
        builder.append_extension(aki)?;
        builder.append_extension(
            KeyUsage::new()
                .digital_signature()
                .data_encipherment()
                .key_encipherment()
                .key_agreement()
                .key_cert_sign()
                .build()?,
        )?;
        builder.sign(key, MessageDigest::sha256())?;
        Ok(builder.build())
    }

    fn sign_detached(
        content: &[u8],
        key: &Self::RsaPrivateKey,
        certificate: &Self::Certificate,
    ) -> Result<Vec<u8>> {
        // The API the agent signs through (`openssl smime -sign`, `PKCS7_sign`): a PKCS#7
        // SignedData is a CMS SignedData of version 1. `BINARY` signs `content` as is:
        // the crate has already made it canonical text.
        let flags = Pkcs7Flags::BINARY | Pkcs7Flags::DETACHED | Pkcs7Flags::NOCERTS;
        let no_certs = Stack::new()?;
        Ok(Pkcs7::sign(certificate, key, &no_certs, content, flags)?.to_der()?)
    }

    fn verify_detached(
        signature: &[u8],
        content: &[u8],
        signers: &[Self::Certificate],
    ) -> Result<()> {
        // The CMS API, unlike PKCS#7, reads signers identified by subjectKeyIdentifier.
        let mut signature = CmsContentInfo::from_der(signature)?;
        let mut certificates = Stack::new()?;
        for signer in signers {
            certificates.push(signer.clone())?;
        }
        let store = X509StoreBuilder::new()?.build();
        signature.verify(
            Some(&certificates),
            Some(&store),
            Some(content),
            None,
            CMSOptions::BINARY | CMSOptions::NOINTERN | CMSOptions::NOVERIFY,
        )?;
        Ok(())
    }
}

fn rsa_only(key: PKey<Private>) -> PrivateKey<PKey<Private>> {
    if key.id() == Id::RSA {
        PrivateKey::Rsa(key)
    } else {
        PrivateKey::Other(algorithm_name(key.id()))
    }
}

fn public_key<T: HasPublic>(key: &PKeyRef<T>) -> Result<PublicKey> {
    let algorithm = if key.id() == Id::RSA {
        let rsa = key.rsa()?;
        KeyAlgorithm::Rsa {
            modulus: rsa.n().to_vec(),
            public_exponent: rsa.e().to_vec(),
        }
    } else {
        KeyAlgorithm::Other(algorithm_name(key.id()))
    };
    if let KeyAlgorithm::Rsa { modulus, .. } = &algorithm
        && modulus.is_empty()
    {
        bail!("the RSA key has an empty modulus");
    }
    Ok(PublicKey {
        spki_der: key.public_key_to_der()?,
        algorithm,
    })
}

fn algorithm_name(id: Id) -> String {
    Nid::from_raw(id.as_raw())
        .short_name()
        .map_or_else(|_| format!("{id:?}"), str::to_string)
}
