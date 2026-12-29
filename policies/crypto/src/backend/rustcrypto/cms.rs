// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Detached CMS SignedData (RFC 5652), the part of it reports use: written and read
//! directly with `der`, as the `cms` crate for this generation of RustCrypto is not
//! released yet.
//!
//! ```text
//! ContentInfo ::= SEQUENCE { contentType (signedData), [0] EXPLICIT SignedData }
//! SignedData ::= SEQUENCE {
//!     version, digestAlgorithms SET, encapContentInfo SEQUENCE { eContentType },
//!     certificates [0] IMPLICIT OPTIONAL, crls [1] IMPLICIT OPTIONAL,
//!     signerInfos SET }
//! SignerInfo ::= SEQUENCE {
//!     version, sid (IssuerAndSerialNumber SEQUENCE | [0] IMPLICIT keyIdentifier),
//!     digestAlgorithm, signedAttrs [0] IMPLICIT SET OPTIONAL,
//!     signatureAlgorithm, signature OCTET STRING, unsignedAttrs [1] IMPLICIT OPTIONAL }
//! ```

use std::time::SystemTime;

use anyhow::{Context, Result, anyhow, bail};
use der::{
    Decode, Encode, Reader, SliceReader, Tag, TagNumber, Tagged,
    asn1::{AnyRef, ObjectIdentifier, OctetStringRef},
    oid::AssociatedOid,
};
use sha2::{Digest, Sha256, Sha384, Sha512};
use spki::{AlgorithmIdentifierRef, DecodePublicKey};
use x509_cert::{
    Certificate, ext::pkix::SubjectKeyIdentifier, name::Name, serial_number::SerialNumber,
    time::Time,
};

const SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
const MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
const SIGNING_TIME: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.5");
const RSA_ENCRYPTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const SHA256_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const SHA384_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.12");
const SHA512_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.13");

fn context(number: u32, constructed: bool) -> Tag {
    TagNumber(number).context_specific(constructed)
}

/// One DER element.
fn tlv(tag: Tag, value: &[u8]) -> Result<Vec<u8>> {
    Ok(AnyRef::new(tag, value)?.to_der()?)
}

fn sequence(elements: &[&[u8]]) -> Result<Vec<u8>> {
    tlv(Tag::Sequence, &elements.concat())
}

/// A DER `SET OF`: its elements sorted by encoding.
fn set_of_value(mut elements: Vec<Vec<u8>>) -> Vec<u8> {
    elements.sort();
    elements.concat()
}

fn attribute(oid: ObjectIdentifier, value: &[u8]) -> Result<Vec<u8>> {
    sequence(&[&oid.to_der()?, &tlv(Tag::Set, value)?])
}

pub(super) fn sign_detached(
    content: &[u8],
    key: &rsa::PrivateKey,
    certificate: &Certificate,
) -> Result<Vec<u8>> {
    let tbs = certificate.tbs_certificate();
    let digest = Sha256::digest(content);
    let signed_attributes = set_of_value(vec![
        attribute(CONTENT_TYPE, &DATA.to_der()?)?,
        attribute(SIGNING_TIME, &Time::try_from(SystemTime::now())?.to_der()?)?,
        attribute(MESSAGE_DIGEST, &OctetStringRef::new(&digest)?.to_der()?)?,
    ]);
    // What is signed is the attributes with their `SET OF` tag (RFC 5652, 5.4).
    let signature = key
        .pkcs1v15_sign::<Sha256>(&tlv(Tag::Set, &signed_attributes)?)
        .context("signing")?;
    let sha256 = AlgorithmIdentifierRef {
        oid: Sha256::OID,
        parameters: None,
    }
    .to_der()?;
    let signer_info = sequence(&[
        &1u8.to_der()?,
        &sequence(&[&tbs.issuer().to_der()?, &tbs.serial_number().to_der()?])?,
        &sha256,
        &tlv(context(0, true), &signed_attributes)?,
        &AlgorithmIdentifierRef {
            oid: RSA_ENCRYPTION,
            parameters: Some(AnyRef::NULL),
        }
        .to_der()?,
        &OctetStringRef::new(&signature)?.to_der()?,
    ])?;
    let signed_data = sequence(&[
        &1u8.to_der()?,
        &tlv(Tag::Set, &sha256)?,
        &sequence(&[&DATA.to_der()?])?,
        &tlv(Tag::Set, &signer_info)?,
    ])?;
    sequence(&[
        &SIGNED_DATA.to_der()?,
        &tlv(context(0, true), &signed_data)?,
    ])
}

/// The elements of a constructed value.
fn children(value: AnyRef<'_>) -> Result<Vec<AnyRef<'_>>> {
    let mut reader = SliceReader::new(value.value())?;
    let mut elements = vec![];
    while !reader.is_finished() {
        elements.push(AnyRef::decode(&mut reader)?);
    }
    Ok(elements)
}

fn expect(value: AnyRef<'_>, tag: Tag, what: &str) -> Result<()> {
    if value.tag() != tag {
        bail!("expected {what}, found {}", value.tag());
    }
    Ok(())
}

fn oid(value: AnyRef<'_>) -> Result<ObjectIdentifier> {
    Ok(value.decode_as()?)
}

pub(super) fn verify_detached(
    signature: &[u8],
    content: &[u8],
    signers: &[Certificate],
) -> Result<()> {
    let content_info = AnyRef::from_der(signature)?;
    expect(content_info, Tag::Sequence, "a ContentInfo")?;
    let [content_type, explicit] = children(content_info)?[..] else {
        bail!("malformed ContentInfo");
    };
    if oid(content_type)? != SIGNED_DATA {
        bail!("not a CMS SignedData");
    }
    expect(explicit, context(0, true), "the SignedData")?;
    let signed_data = AnyRef::from_der(explicit.value())?;
    expect(signed_data, Tag::Sequence, "a SignedData")?;
    let elements = children(signed_data)?;
    let (Some(encap), Some(signer_infos)) = (elements.get(2), elements.last()) else {
        bail!("malformed SignedData");
    };
    expect(*encap, Tag::Sequence, "an EncapsulatedContentInfo")?;
    let [content_type] = children(*encap)?[..] else {
        bail!("the signature is not detached");
    };
    if oid(content_type)? != DATA {
        bail!("the signed content is not data");
    }
    expect(*signer_infos, Tag::Set, "the SignerInfos")?;
    let signer_infos = children(*signer_infos)?;
    if signer_infos.is_empty() {
        bail!("the signature has no signer");
    }
    // As `CMS_verify`: every signer must verify.
    for signer_info in signer_infos {
        verify_signer(signer_info, content, signers)?;
    }
    Ok(())
}

fn verify_signer(signer_info: AnyRef<'_>, content: &[u8], signers: &[Certificate]) -> Result<()> {
    expect(signer_info, Tag::Sequence, "a SignerInfo")?;
    let mut elements = children(signer_info)?.into_iter();
    let mut next = |what: &str| elements.next().ok_or_else(|| anyhow!("missing {what}"));
    let _version = next("version")?;
    let sid = next("signer identifier")?;
    let digest_algorithm = next("digest algorithm")?;
    let mut field = next("signature algorithm")?;
    let signed_attributes = if field.tag() == context(0, true) {
        let attributes = field;
        field = next("signature algorithm")?;
        Some(attributes)
    } else {
        None
    };
    let signature_algorithm = field;
    let signature = next("signature")?;
    expect(signature, Tag::OctetString, "the signature")?;

    let certificate = signers
        .iter()
        .find(|certificate| identifies(sid, certificate).unwrap_or(false))
        .ok_or_else(|| anyhow!("signer certificate not found"))?;
    let key = rsa::PublicKey::from_public_key_der(
        &certificate
            .tbs_certificate()
            .subject_public_key_info()
            .to_der()?,
    )
    .context("reading the signer key")?;
    let input = Input {
        content,
        signed_attributes,
        signature: signature.value(),
        signature_algorithm: algorithm(signature_algorithm)?,
        key: &key,
    };
    match algorithm(digest_algorithm)? {
        oid if oid == Sha256::OID => input.verify::<Sha256>(SHA256_WITH_RSA),
        oid if oid == Sha384::OID => input.verify::<Sha384>(SHA384_WITH_RSA),
        oid if oid == Sha512::OID => input.verify::<Sha512>(SHA512_WITH_RSA),
        other => bail!("unsupported digest algorithm {other}"),
    }
}

/// The algorithm of an `AlgorithmIdentifier`.
fn algorithm(identifier: AnyRef<'_>) -> Result<ObjectIdentifier> {
    expect(identifier, Tag::Sequence, "an AlgorithmIdentifier")?;
    let elements = children(identifier)?;
    oid(*elements
        .first()
        .ok_or_else(|| anyhow!("empty AlgorithmIdentifier"))?)
}

/// Whether `sid` designates `certificate`: by issuer and serial number, or by
/// subjectKeyIdentifier, which only a certificate with that extension has.
fn identifies(sid: AnyRef<'_>, certificate: &Certificate) -> Result<bool> {
    let tbs = certificate.tbs_certificate();
    if sid.tag() == Tag::Sequence {
        let [issuer, serial] = children(sid)?[..] else {
            bail!("malformed IssuerAndSerialNumber");
        };
        let issuer = Name::from_der(&issuer.to_der()?)?;
        let serial = SerialNumber::from_der(&serial.to_der()?)?;
        return Ok(tbs.issuer() == &issuer && tbs.serial_number() == &serial);
    }
    if sid.tag() == context(0, false) {
        return Ok(tbs
            .get_extension::<SubjectKeyIdentifier>()?
            .is_some_and(|(_, ski)| ski.0.as_bytes() == sid.value()));
    }
    bail!("unsupported signer identifier {}", sid.tag())
}

struct Input<'a> {
    content: &'a [u8],
    signed_attributes: Option<AnyRef<'a>>,
    signature: &'a [u8],
    signature_algorithm: ObjectIdentifier,
    key: &'a rsa::PublicKey,
}

impl Input<'_> {
    /// `with_rsa` is the signature algorithm that names the digest too; a signer may
    /// also use `rsaEncryption`, as OpenSSL does.
    fn verify<D: Digest + AssociatedOid>(&self, with_rsa: ObjectIdentifier) -> Result<()> {
        if self.signature_algorithm != RSA_ENCRYPTION && self.signature_algorithm != with_rsa {
            bail!(
                "unsupported signature algorithm {}",
                self.signature_algorithm
            );
        }
        let digest = D::digest(self.content);
        let Some(attributes) = self.signed_attributes else {
            return Ok(self
                .key
                .pkcs1v15_verify::<D>(self.content, self.signature)?);
        };
        let attributes_der = tlv(Tag::Set, attributes.value())?;
        // The signature covers the attributes, which hold the content digest.
        self.key
            .pkcs1v15_verify::<D>(&attributes_der, self.signature)
            .context("bad signature")?;
        let [digest_value] = attribute_values(attributes, MESSAGE_DIGEST)?[..] else {
            bail!("the message digest attribute must have one value");
        };
        expect(digest_value, Tag::OctetString, "a message digest")?;
        if digest_value.value() != &digest[..] {
            bail!("the content does not match its signature: wrong digest");
        }
        let [content_type] = attribute_values(attributes, CONTENT_TYPE)?[..] else {
            bail!("the content type attribute must have one value");
        };
        if oid(content_type)? != DATA {
            bail!("the content type attribute is not data");
        }
        Ok(())
    }
}

/// The values of the only attribute of type `wanted`.
fn attribute_values(attributes: AnyRef<'_>, wanted: ObjectIdentifier) -> Result<Vec<AnyRef<'_>>> {
    let mut found = None;
    for attribute in children(attributes)? {
        let [attribute_type, values] = children(attribute)?[..] else {
            bail!("malformed attribute");
        };
        if oid(attribute_type)? == wanted {
            if found.is_some() {
                bail!("the attribute {wanted} appears twice");
            }
            expect(values, Tag::Set, "attribute values")?;
            found = Some(children(values)?);
        }
    }
    found.ok_or_else(|| anyhow!("missing attribute {wanted}"))
}
