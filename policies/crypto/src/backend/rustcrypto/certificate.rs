// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! X.509 certificates: the agent certificate, and the node id in a subject.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use der::{
    Decode, Encode, Tag, Tagged,
    asn1::{
        Ia5StringRef, ObjectIdentifier, OctetString, PrintableStringRef, SetOfVec, Utf8StringRef,
    },
};
use rsa::{pkcs1v15::SigningKey, sha2::Sha256};
use sha1::{Digest, Sha1};
use spki::{SubjectPublicKeyInfo, SubjectPublicKeyInfoRef};
use x509_cert::{
    Certificate,
    attr::AttributeTypeAndValue,
    builder::{Builder, CertificateBuilder, profile::BuilderProfile},
    certificate::TbsCertificate,
    ext::{
        Extension, ToExtension,
        pkix::{
            AuthorityKeyIdentifier, BasicConstraints, KeyUsage, KeyUsages, SubjectKeyIdentifier,
            name::GeneralName,
        },
    },
    name::{Name, RdnSequence, RelativeDistinguishedName},
    serial_number::SerialNumber,
    time::Validity,
};

use crate::backend::AGENT_CERTIFICATE_VALIDITY_DAYS;

/// `userId`, where Rudder puts the node id.
const UID: ObjectIdentifier = ObjectIdentifier::new_unwrap("0.9.2342.19200300.100.1.1");

pub(super) fn subject_uids(certificate: &Certificate) -> Result<Vec<String>> {
    certificate
        .tbs_certificate()
        .subject()
        .iter()
        .filter(|attribute| attribute.oid == UID)
        .map(|attribute| directory_string(&attribute.value.to_der()?))
        .collect()
}

/// The string types OpenSSL turns into UTF-8 for a `UID`, but BMPString and
/// UniversalString, which no tool writes for it.
fn directory_string(der: &[u8]) -> Result<String> {
    let value = der::asn1::AnyRef::from_der(der)?;
    Ok(match value.tag() {
        Tag::Utf8String => Utf8StringRef::try_from(value)?.as_str().to_string(),
        Tag::PrintableString => PrintableStringRef::try_from(value)?.as_str().to_string(),
        Tag::Ia5String => Ia5StringRef::try_from(value)?.as_str().to_string(),
        other => bail!("unsupported string type {other} for the UID"),
    })
}

pub(super) fn create_agent_certificate(
    key: &rsa::PrivateKey,
    node_id: &str,
) -> Result<Certificate> {
    let public_key = SubjectPublicKeyInfo::from_key(&key.to_public_key())?;
    let profile = AgentProfile {
        name: uid_name(node_id)?,
    };
    // As `openssl req -x509`: up to 159 random bits, so a positive integer in 20 bytes.
    let serial = SerialNumber::generate_with_prefix(
        &[],
        19,
        &mut getrandom::rand_core::UnwrapErr(getrandom::SysRng),
    )
    .map_err(|e| anyhow!("drawing a serial number: {e}"))?;
    let validity = Validity::from_now(Duration::from_secs(
        u64::from(AGENT_CERTIFICATE_VALIDITY_DAYS) * 24 * 60 * 60,
    ))?;
    let builder = CertificateBuilder::new(profile, serial, validity, public_key)?;
    let signer = SigningKey::<Sha256>::new(key.clone());
    builder
        .build::<_, rsa::pkcs1v15::Signature>(&signer)
        .context("signing the certificate")
}

/// `UID=<node_id>`, as a UTF8String. Built rather than parsed from RFC 4514, where a
/// node id with a `,` or `+` would mean something else.
fn uid_name(node_id: &str) -> Result<Name> {
    let attribute = AttributeTypeAndValue {
        oid: UID,
        value: Utf8StringRef::new(node_id)?.into(),
    };
    let rdn = RelativeDistinguishedName::from(SetOfVec::try_from(vec![attribute])?);
    let mut sequence = RdnSequence::default();
    sequence.push(rdn);
    // `Name` is only built from DER outside the `hazmat` feature.
    Ok(Name::from_der(&sequence.to_der()?)?)
}

/// The `agent_cert` section of `openssl-agent.cnf`.
struct AgentProfile {
    name: Name,
}

impl BuilderProfile for AgentProfile {
    fn get_issuer(&self, _subject: &Name) -> Name {
        self.name.clone()
    }

    fn get_subject(&self) -> Name {
        self.name.clone()
    }

    fn build_extensions(
        &self,
        spk: SubjectPublicKeyInfoRef<'_>,
        _issuer_spk: SubjectPublicKeyInfoRef<'_>,
        tbs: &TbsCertificate,
    ) -> x509_cert::builder::Result<Vec<Extension>> {
        // OpenSSL's `hash` method: SHA-1 of the public key bits.
        let key_id = OctetString::new(Sha1::digest(spk.subject_public_key.raw_bytes()).to_vec())?;
        let basic_constraints = BasicConstraints {
            ca: true,
            path_len_constraint: None,
        };
        let subject_key_id = SubjectKeyIdentifier(key_id.clone());
        let authority_key_id = AuthorityKeyIdentifier {
            key_identifier: Some(key_id),
            authority_cert_issuer: Some(vec![GeneralName::DirectoryName(tbs.issuer().clone())]),
            authority_cert_serial_number: Some(tbs.serial_number().clone()),
        };
        let key_usage = KeyUsage(
            KeyUsages::DigitalSignature
                | KeyUsages::KeyEncipherment
                | KeyUsages::DataEncipherment
                | KeyUsages::KeyAgreement
                | KeyUsages::KeyCertSign,
        );
        let subject = tbs.subject();
        let none = Vec::new();
        Ok(vec![
            (false, &basic_constraints).to_extension(subject, &none)?,
            (false, &subject_key_id).to_extension(subject, &none)?,
            (false, &authority_key_id).to_extension(subject, &none)?,
            (false, &key_usage).to_extension(subject, &none)?,
        ])
    }
}
