// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! X.509 certificates. The agent certificate binds a node id (the `UID` of its subject)
//! to the agent key; under pinning, that binding is all it carries.

use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use openssl::{
    asn1::{Asn1Time, Asn1TimeRef},
    bn::{BigNum, MsbOption},
    hash::MessageDigest,
    nid::Nid,
    pkey::Id,
    x509::{
        X509, X509NameBuilder,
        extension::{AuthorityKeyIdentifier, BasicConstraints, KeyUsage, SubjectKeyIdentifier},
    },
};
use rudder_commons::fs::atomic_write_strict;

use crate::{
    file,
    key::{
        PublicKeyHash,
        rsa::{self, RsaPrivateKey},
    },
};

/// How long the agent certificate is valid.
const VALIDITY_DAYS: u32 = 3650;

/// What Rudder reads from a certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateInfo {
    /// The `UID` attribute of the subject, where Rudder puts the node id. `None` for a
    /// certificate without one, such as a user certificate in HTTPS + CA mode.
    pub subject_uid: Option<String>,
    /// Equal to the `public_key_hash` of the key the certificate was made for.
    pub public_key_hash: PublicKeyHash,
    /// The validity dates are for display only: under pinning, expiry is not a security
    /// control (see `cryptography.md`).
    pub not_before: SystemTime,
    pub not_after: SystemTime,
}

impl CertificateInfo {
    pub fn read(path: &Path) -> Result<Self> {
        AgentCertificate::read_any(path)?.info()
    }

    /// Reads the first certificate, when there are several.
    pub fn from_pem(pem: &[u8]) -> Result<Self> {
        AgentCertificate::parse(pem)?.info()
    }
}

/// A certificate for the agent key, made as `agent check` makes it:
///
/// ```text
/// openssl req -new -batch -sha256 -key localhost.priv -x509 -days 3650 \
///   -extensions agent_cert -config openssl-agent.cnf -subj "/UID=<node id>"
/// ```
///
/// with the `agent_cert` extensions of `openssl-agent.cnf` (`rudder-packages`).
///
/// [`Self::read`] and [`Self::from_pem`] only accept an RSA key, as agent keys are.
#[derive(Debug)]
pub struct AgentCertificate(X509);

impl AgentCertificate {
    /// Self-signed by `key`, valid from now for 10 years.
    pub fn create(key: &RsaPrivateKey, node_id: &str) -> Result<Self> {
        check_node_id(node_id)?;
        let key = key.to_pkey()?;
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
        builder.set_pubkey(&key)?;
        builder.set_not_before(&*Asn1Time::days_from_now(0)?)?;
        builder.set_not_after(&*Asn1Time::days_from_now(VALIDITY_DAYS)?)?;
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
        builder.sign(&key, MessageDigest::sha256())?;
        Ok(Self(builder.build()))
    }

    /// [`Self::from_pem`], from a file.
    pub fn read(path: &Path) -> Result<Self> {
        let certificate = Self::read_any(path)?;
        certificate
            .check_rsa_key()
            .with_context(|| format!("parsing certificate file '{}'", path.display()))?;
        Ok(certificate)
    }

    /// The first certificate of `pem`, for an RSA key of at least
    /// [`RsaKeySize::MINIMUM`](rsa::RsaKeySize::MINIMUM): agent keys are RSA. The rest of
    /// the profile is not checked, so a certificate the user issued for the agent key is
    /// accepted.
    pub fn from_pem(pem: &[u8]) -> Result<Self> {
        let certificate = Self::parse(pem)?;
        certificate.check_rsa_key()?;
        Ok(certificate)
    }

    /// A certificate file, for a key of any algorithm.
    fn read_any(path: &Path) -> Result<Self> {
        let pem = file::read(path)
            .with_context(|| format!("reading certificate file '{}'", path.display()))?;
        Self::parse(&pem).with_context(|| format!("parsing certificate file '{}'", path.display()))
    }

    /// The first certificate of `pem`, for a key of any algorithm.
    fn parse(pem: &[u8]) -> Result<Self> {
        Ok(Self(X509::from_pem(pem)?))
    }

    fn check_rsa_key(&self) -> Result<()> {
        rsa::checked(self.0.public_key()?)?;
        Ok(())
    }

    /// The key may be of any algorithm (a user certificate in HTTPS + CA mode), but an
    /// RSA key must meet [`RsaKeySize::MINIMUM`](rsa::RsaKeySize::MINIMUM).
    pub fn info(&self) -> Result<CertificateInfo> {
        let key = self.0.public_key()?;
        if key.id() == Id::RSA {
            self.check_rsa_key()?;
        }
        Ok(CertificateInfo {
            subject_uid: self.subject_uid()?,
            public_key_hash: PublicKeyHash::of_spki(&key.public_key_to_der()?),
            not_before: system_time(self.0.not_before())?,
            not_after: system_time(self.0.not_after())?,
        })
    }

    /// Several `UID` attributes are refused: readers would not agree on the node id
    /// (relayd takes the first `UID`, the webapp the first attribute of any type).
    fn subject_uid(&self) -> Result<Option<String>> {
        let mut uids = self.0.subject_name().entries_by_nid(Nid::USERID);
        match (uids.next(), uids.next()) {
            (None, _) => Ok(None),
            (Some(uid), None) => Ok(Some(uid.data().to_string()?)),
            (Some(_), Some(_)) => bail!("the certificate subject has several UID attributes"),
        }
    }

    pub fn to_pem(&self) -> Result<Vec<u8>> {
        Ok(self.0.to_pem()?)
    }

    /// Writes the certificate to a file, atomically replacing an existing one.
    pub fn write(&self, path: &Path) -> Result<()> {
        atomic_write_strict(path, &self.to_pem()?, file::PUBLIC_MODE)
            .with_context(|| format!("writing certificate file '{}'", path.display()))
    }
}

fn system_time(time: &Asn1TimeRef) -> Result<SystemTime> {
    let since_epoch = Asn1Time::from_unix(0)?.diff(time)?;
    // Both have the same sign, negative before 1970
    let days = Duration::from_secs(u64::from(since_epoch.days.unsigned_abs()) * 24 * 3600);
    let duration = days + Duration::from_secs(since_epoch.secs.unsigned_abs().into());
    Ok(if since_epoch.days < 0 || since_epoch.secs < 0 {
        UNIX_EPOCH - duration
    } else {
        UNIX_EPOCH + duration
    })
}

/// The node id is an opaque name here: its format is checked where it is read.
pub(crate) fn check_node_id(node_id: &str) -> Result<()> {
    if node_id.is_empty() {
        bail!("cannot create a certificate for an empty node id");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use openssl::{
        ec::{EcGroup, EcKey},
        pkey::{PKey, Private},
        rsa::Rsa,
        x509::X509Name,
    };
    use pretty_assertions::assert_eq;

    use super::*;

    /// `cert-nodeid-ok-linux.pem` from the webapp's `CertificateTest`, which pins the same
    /// node id and key hash: both implementations must agree.
    const WEBAPP_CERTIFICATE: &str = include_str!("../tests/files/cert-nodeid-ok-linux.pem");

    static KEY: LazyLock<PKey<Private>> =
        LazyLock::new(|| PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap());

    /// A minimal self-signed certificate with the given subject.
    fn certificate(subject: &[(Nid, &str)]) -> Vec<u8> {
        certificate_for(&KEY, subject)
    }

    fn certificate_for(key: &PKey<Private>, subject: &[(Nid, &str)]) -> Vec<u8> {
        let mut name = X509NameBuilder::new().unwrap();
        for (nid, value) in subject {
            name.append_entry_by_nid(*nid, value).unwrap();
        }
        let name: X509Name = name.build();
        let mut builder = X509::builder().unwrap();
        builder.set_version(2).unwrap();
        builder.set_subject_name(&name).unwrap();
        builder.set_issuer_name(&name).unwrap();
        builder.set_pubkey(key).unwrap();
        builder
            .set_not_before(&Asn1Time::days_from_now(0).unwrap())
            .unwrap();
        builder
            .set_not_after(&Asn1Time::days_from_now(3650).unwrap())
            .unwrap();
        builder.sign(key, MessageDigest::sha256()).unwrap();
        builder.build().to_pem().unwrap()
    }

    #[test]
    fn rsa_keys_must_meet_the_minimum_size_other_algorithms_pass() {
        let subject = [(Nid::USERID, "root")];
        let weak = PKey::from_rsa(Rsa::generate(2047).unwrap()).unwrap();
        let err = CertificateInfo::from_pem(&certificate_for(&weak, &subject))
            .unwrap_err()
            .to_string();
        assert!(err.contains("below the minimum of 2048 bits"), "{err}");

        // A user certificate in HTTPS + CA mode may hold an EC key.
        let group = EcGroup::from_curve_name(Nid::SECP384R1).unwrap();
        let ec = PKey::from_ec_key(EcKey::generate(&group).unwrap()).unwrap();
        CertificateInfo::from_pem(&certificate_for(&ec, &subject)).unwrap();
    }

    #[test]
    fn matches_the_webapp() {
        let info = CertificateInfo::from_pem(WEBAPP_CERTIFICATE.as_bytes()).unwrap();
        assert_eq!(
            info.subject_uid.as_deref(),
            Some("67e00959-ccda-430d-b6c2-ad1f3e89276a")
        );
        assert_eq!(
            info.public_key_hash.to_string(),
            "sha256//hT8Eme1WclKhxW2J9npkysfIZJhyW+xLcYdpDDTZHCo="
        );
        // 2023-03-21T10:00:25Z and 2033-03-18T10:00:25Z
        assert_eq!(
            info.not_before,
            UNIX_EPOCH + Duration::from_secs(1679392825)
        );
        assert_eq!(info.not_after, UNIX_EPOCH + Duration::from_secs(1994752825));
    }

    #[test]
    fn reads_the_node_id_and_the_key_hash() {
        let pem = certificate(&[(Nid::USERID, "root")]);
        let info = CertificateInfo::from_pem(&pem).unwrap();
        assert_eq!(info.subject_uid.as_deref(), Some("root"));
        assert_eq!(
            info.public_key_hash,
            PublicKeyHash::of_spki(&KEY.public_key_to_der().unwrap())
        );
    }

    #[test]
    fn converts_dates() {
        for (asn1, expected) in [
            ("19700101000000Z", UNIX_EPOCH),
            ("19691231235959Z", UNIX_EPOCH - Duration::from_secs(1)),
            ("19691230235959Z", UNIX_EPOCH - Duration::from_secs(86_401)),
            ("20380119031408Z", UNIX_EPOCH + Duration::from_secs(1 << 31)),
        ] {
            let time = Asn1Time::from_str(asn1).unwrap();
            assert_eq!(system_time(&time).unwrap(), expected, "{asn1}");
        }
    }

    #[test]
    fn subject_uid_is_optional_but_unique() {
        let pem = certificate(&[(Nid::COMMONNAME, "server.example.com")]);
        assert_eq!(CertificateInfo::from_pem(&pem).unwrap().subject_uid, None);

        let pem = certificate(&[(Nid::USERID, "node1"), (Nid::USERID, "node2")]);
        assert!(CertificateInfo::from_pem(&pem).is_err());
    }

    #[test]
    fn reads_the_first_certificate() {
        let first = certificate(&[(Nid::USERID, "root")]);
        let second = certificate(&[(Nid::USERID, "node")]);
        assert_eq!(
            CertificateInfo::from_pem(&[first.clone(), second].concat()).unwrap(),
            CertificateInfo::from_pem(&first).unwrap()
        );
    }

    #[test]
    fn rejects_what_is_not_a_certificate() {
        for pem in [
            Vec::new(),
            b"garbage".to_vec(),
            KEY.public_key_to_pem().unwrap(),
            KEY.private_key_to_pem_pkcs8().unwrap(),
        ] {
            assert!(CertificateInfo::from_pem(&pem).is_err());
        }
    }

    fn agent_key() -> RsaPrivateKey {
        RsaPrivateKey::from_pem(&KEY.private_key_to_pem_pkcs8().unwrap()).unwrap()
    }

    #[test]
    fn creates_agent_certificates() {
        let key = agent_key();
        let certificate = AgentCertificate::create(&key, "root").unwrap();
        let info = certificate.info().unwrap();
        assert_eq!(info.subject_uid.as_deref(), Some("root"));
        assert_eq!(info.public_key_hash, key.info().unwrap().public_key_hash);
        assert_eq!(
            CertificateInfo::from_pem(&certificate.to_pem().unwrap()).unwrap(),
            info
        );

        let x509 = X509::from_pem(&certificate.to_pem().unwrap()).unwrap();
        assert!(x509.verify(&KEY).unwrap(), "self-signed by the agent key");
        let validity = x509.not_before().diff(x509.not_after()).unwrap();
        assert_eq!(validity.days, 3650);
        let mut name = X509NameBuilder::new().unwrap();
        name.append_entry_by_nid(Nid::USERID, "root").unwrap();
        let name = name.build().to_der().unwrap();
        assert_eq!(x509.subject_name().to_der().unwrap(), name);
        assert_eq!(x509.issuer_name().to_der().unwrap(), name);
        // Compared with `openssl req` and `openssl-agent.cnf` when written: same
        // extensions, in the same order, none critical.
        let text = String::from_utf8(x509.to_text().unwrap()).unwrap();
        let mut previous = 0;
        for extension in [
            "X509v3 Basic Constraints: \n                CA:TRUE",
            "X509v3 Subject Key Identifier",
            "X509v3 Authority Key Identifier",
            "DirName:/UID=root",
            "serial:",
            "X509v3 Key Usage: \n                Digital Signature, Key Encipherment, \
             Data Encipherment, Key Agreement, Certificate Sign",
        ] {
            let position = text
                .find(extension)
                .unwrap_or_else(|| panic!("{extension} missing in:\n{text}"));
            assert!(position > previous, "{extension} out of order in:\n{text}");
            previous = position;
        }
        assert!(!text.contains("critical"), "{text}");
        assert_eq!(
            x509.subject_key_id().unwrap().as_slice(),
            x509.authority_key_id().unwrap().as_slice()
        );
    }

    #[test]
    fn reads_agent_certificates() {
        let key = agent_key();
        let created = AgentCertificate::create(&key, "node").unwrap();
        let read = AgentCertificate::from_pem(&created.to_pem().unwrap()).unwrap();
        assert_eq!(read.info().unwrap(), created.info().unwrap());

        let group = openssl::ec::EcGroup::from_curve_name(Nid::SECP384R1).unwrap();
        let ec = PKey::from_ec_key(openssl::ec::EcKey::generate(&group).unwrap()).unwrap();
        let err = AgentCertificate::from_pem(&certificate_for(&ec, &[(Nid::USERID, "node")]))
            .unwrap_err()
            .to_string();
        assert!(err.contains("expected an RSA key"), "{err}");
    }

    #[test]
    fn agent_certificate_serials_are_random() {
        let key = agent_key();
        let serial = |c: &AgentCertificate| {
            X509::from_pem(&c.to_pem().unwrap())
                .unwrap()
                .serial_number()
                .to_bn()
                .unwrap()
        };
        let first = AgentCertificate::create(&key, "root").unwrap();
        let second = AgentCertificate::create(&key, "root").unwrap();
        assert_ne!(serial(&first), serial(&second));
        assert!(serial(&first).num_bits() <= 159);
    }

    #[test]
    fn agent_certificate_needs_a_node_id() {
        assert!(AgentCertificate::create(&agent_key(), "").is_err());
    }

    #[test]
    fn writes_an_agent_certificate_that_reads_back() {
        let dir = file::tempdir();
        let path = dir.path().join("agent.cert");
        let certificate = AgentCertificate::create(&agent_key(), "root").unwrap();
        certificate.write(&path).unwrap();
        assert_eq!(
            CertificateInfo::read(&path).unwrap(),
            certificate.info().unwrap()
        );
    }
}
