// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! X.509 certificates. The agent certificate binds a node id (the `UID` of its subject)
//! to the agent key; under pinning, that binding is all it carries.

use std::{fmt, path::Path};

use anyhow::Context;
use anyhow::{Result, bail};

use crate::backend::{Backend, KeyAlgorithm};
use crate::file::{self, ReadFile, Visibility};
use crate::{
    key::{
        PublicKeyHash,
        rsa::{RsaKeySize, RsaPrivateKey},
    },
    pem,
};

/// What Rudder reads from a certificate.
///
/// Validity dates are left out: under pinning, expiry is not a security control (see
/// `cryptography.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertificateInfo {
    /// The `UID` attribute of the subject, where Rudder puts the node id. `None` for a
    /// certificate without one, such as a user certificate in HTTPS + CA mode.
    pub subject_uid: Option<String>,
    /// Equal to the `public_key_hash` of the key the certificate was made for.
    pub public_key_hash: PublicKeyHash,
}

impl CertificateInfo {
    /// Reads a certificate file, and fails if anyone but its owner could modify it.
    pub fn read<B: Backend>(path: &Path) -> Result<Self> {
        AgentCertificate::<B>::read_any(path)?.info()
    }

    /// Reads exactly one PEM certificate: a file holding anything else, even an extra
    /// certificate, is refused.
    pub fn from_pem<B: Backend>(pem: &[u8]) -> Result<Self> {
        AgentCertificate::<B>::parse(pem)?.info()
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
/// Held by the backend, which reads any certificate: [`Self::read`] and
/// [`Self::from_pem`] only accept an RSA key, as agent keys are.
pub struct AgentCertificate<B: Backend>(B::Certificate);

impl<B: Backend> fmt::Debug for AgentCertificate<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("AgentCertificate").field(&self.0).finish()
    }
}

impl<B: Backend> Clone for AgentCertificate<B> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<B: Backend> AgentCertificate<B> {
    /// Self-signed by `key`, valid from now for 10 years.
    pub fn create(key: &RsaPrivateKey<B>, node_id: &str) -> Result<Self> {
        if node_id.is_empty() {
            bail!("cannot create a certificate for an empty node id");
        }
        Ok(Self(B::create_agent_certificate(
            key.backend_key(),
            node_id,
        )?))
    }

    /// Reads an agent certificate file, and fails if anyone but its owner could modify
    /// it.
    pub fn read(path: &Path) -> Result<Self> {
        let certificate = Self::read_any(path)?;
        certificate
            .rsa_key_size()
            .with_context(|| format!("parsing certificate file '{}'", path.display()))?;
        Ok(certificate)
    }

    /// Exactly one PEM certificate, for an RSA key of at least [`RsaKeySize::MINIMUM`]:
    /// agent keys are RSA. The rest of the profile is not checked, so a certificate the
    /// user issued for the agent key is accepted.
    pub fn from_pem(pem: &[u8]) -> Result<Self> {
        let certificate = Self::parse(pem)?;
        certificate.rsa_key_size()?;
        Ok(certificate)
    }

    /// A certificate file, for a key of any algorithm.
    fn read_any(path: &Path) -> Result<Self> {
        let file = ReadFile::read(path)
            .with_context(|| format!("reading certificate file '{}'", path.display()))?;
        let certificate = Self::parse(file.content())
            .with_context(|| format!("parsing certificate file '{}'", path.display()))?;
        file.check_access(Visibility::Public).with_context(|| {
            format!(
                "unsafe permissions on certificate file '{}'",
                path.display()
            )
        })?;
        Ok(certificate)
    }

    /// Exactly one PEM certificate, for a key of any algorithm.
    fn parse(pem: &[u8]) -> Result<Self> {
        let label = pem::single_label(pem)?;
        if label != b"CERTIFICATE" {
            bail!(
                "expected a certificate, found PEM type '{}'",
                String::from_utf8_lossy(label)
            );
        }
        Ok(Self(B::certificate_from_pem(pem)?))
    }

    fn rsa_key_size(&self) -> Result<RsaKeySize> {
        RsaKeySize::of(&B::certificate_public_key(&self.0)?)
    }

    /// The key may be of any algorithm (a user certificate in HTTPS + CA mode), but an
    /// RSA key must meet [`RsaKeySize::MINIMUM`].
    pub fn info(&self) -> Result<CertificateInfo> {
        let key = B::certificate_public_key(&self.0)?;
        if let KeyAlgorithm::Rsa { .. } = key.algorithm {
            RsaKeySize::of(&key)?;
        }
        Ok(CertificateInfo {
            subject_uid: subject_uid(B::certificate_subject_uids(&self.0)?)?,
            public_key_hash: PublicKeyHash::of::<B>(&key),
        })
    }

    pub(crate) fn backend_certificate(&self) -> &B::Certificate {
        &self.0
    }

    pub(crate) fn public_key(&self) -> Result<crate::backend::PublicKey> {
        B::certificate_public_key(&self.0)
    }

    pub fn to_pem(&self) -> Result<Vec<u8>> {
        B::certificate_to_pem(&self.0)
    }

    /// Writes the certificate to a new file. An existing one is never replaced: move it
    /// to a backup first, as `agent check` does.
    pub fn write(&self, path: &Path) -> Result<()> {
        file::create(path, &self.to_pem()?, Visibility::Public)
            .with_context(|| format!("creating certificate file '{}'", path.display()))
    }
}

/// Several `UID` attributes are refused: readers would not agree on the node id (relayd
/// takes the first `UID`, the webapp the first attribute of any type).
fn subject_uid(uids: Vec<String>) -> Result<Option<String>> {
    let mut uids = uids.into_iter();
    match (uids.next(), uids.next()) {
        (None, _) => Ok(None),
        (Some(uid), None) => Ok(Some(uid)),
        (Some(_), Some(_)) => bail!("the certificate subject has several UID attributes"),
    }
}

/// Where a standard installation keeps the agent certificate.
pub fn agent_certificate_default_path() -> &'static Path {
    #[cfg(unix)]
    let path = "/opt/rudder/etc/ssl/agent.cert";
    #[cfg(windows)]
    let path = r"C:\Program Files\Rudder\etc\ssl\localhost.cert";
    Path::new(path)
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use openssl::{
        asn1::Asn1Time,
        ec::{EcGroup, EcKey},
        hash::MessageDigest,
        nid::Nid,
        pkey::{PKey, Private},
        rsa::Rsa,
        x509::{X509, X509Name, X509NameBuilder},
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

    fn rsa_keys_must_meet_the_minimum_size_other_algorithms_pass<B: Backend>() {
        let subject = [(Nid::USERID, "root")];
        let weak = PKey::from_rsa(Rsa::generate(2047).unwrap()).unwrap();
        let err = CertificateInfo::from_pem::<B>(&certificate_for(&weak, &subject))
            .unwrap_err()
            .to_string();
        assert!(err.contains("below the minimum of 2048 bits"), "{err}");

        // A user certificate in HTTPS + CA mode may hold an EC key.
        let group = EcGroup::from_curve_name(Nid::SECP384R1).unwrap();
        let ec = PKey::from_ec_key(EcKey::generate(&group).unwrap()).unwrap();
        CertificateInfo::from_pem::<B>(&certificate_for(&ec, &subject)).unwrap();
    }

    fn matches_the_webapp<B: Backend>() {
        let info = CertificateInfo::from_pem::<B>(WEBAPP_CERTIFICATE.as_bytes()).unwrap();
        assert_eq!(
            info.subject_uid.as_deref(),
            Some("67e00959-ccda-430d-b6c2-ad1f3e89276a")
        );
        assert_eq!(
            info.public_key_hash.to_string(),
            "sha256//hT8Eme1WclKhxW2J9npkysfIZJhyW+xLcYdpDDTZHCo="
        );
    }

    fn reads_the_node_id_and_the_key_hash<B: Backend>() {
        let pem = certificate(&[(Nid::USERID, "root")]);
        assert_eq!(
            CertificateInfo::from_pem::<B>(&pem).unwrap(),
            CertificateInfo {
                subject_uid: Some("root".to_string()),
                public_key_hash: PublicKeyHash::of_openssl(&KEY),
            }
        );
    }

    fn subject_uid_is_optional_but_unique<B: Backend>() {
        let pem = certificate(&[(Nid::COMMONNAME, "server.example.com")]);
        assert_eq!(
            CertificateInfo::from_pem::<B>(&pem).unwrap().subject_uid,
            None
        );

        let pem = certificate(&[(Nid::USERID, "node1"), (Nid::USERID, "node2")]);
        assert!(CertificateInfo::from_pem::<B>(&pem).is_err());
    }

    fn rejects_anything_but_one_certificate<B: Backend>() {
        let cert = WEBAPP_CERTIFICATE.as_bytes();
        for pem in [
            [cert, cert].concat(),
            [cert, &KEY.private_key_to_pem_pkcs8().unwrap()].concat(),
            KEY.public_key_to_pem().unwrap(),
            b"-----BEGIN CERTIFICATE-----\nnot base64\n-----END CERTIFICATE-----\n".to_vec(),
        ] {
            assert!(CertificateInfo::from_pem::<B>(&pem).is_err());
        }
    }

    #[cfg(unix)]
    fn read_checks_permissions_for_a_public_file<B: Backend>() {
        use std::{
            fs::{self, Permissions},
            os::unix::fs::PermissionsExt,
        };

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.cert");
        fs::write(&path, WEBAPP_CERTIFICATE).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        CertificateInfo::read::<B>(&path).unwrap();

        fs::set_permissions(&path, Permissions::from_mode(0o664)).unwrap();
        let err = format!("{:#}", CertificateInfo::read::<B>(&path).unwrap_err());
        assert!(err.contains("unsafe permissions"), "{err}");
    }

    fn agent_key<B: Backend>() -> RsaPrivateKey<B> {
        RsaPrivateKey::<B>::from_pem(&KEY.private_key_to_pem_pkcs8().unwrap()).unwrap()
    }

    fn creates_agent_certificates<B: Backend>() {
        let key = agent_key::<B>();
        let certificate = AgentCertificate::<B>::create(&key, "root").unwrap();
        let expected = CertificateInfo {
            subject_uid: Some("root".to_string()),
            public_key_hash: key.info().unwrap().public_key_hash,
        };
        assert_eq!(certificate.info().unwrap(), expected);
        assert_eq!(
            CertificateInfo::from_pem::<B>(&certificate.to_pem().unwrap()).unwrap(),
            expected
        );

        // Read by OpenSSL, whatever the backend that wrote it.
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

    fn reads_agent_certificates<B: Backend>() {
        let key = agent_key::<B>();
        let created = AgentCertificate::<B>::create(&key, "node").unwrap();
        let read = AgentCertificate::<B>::from_pem(&created.to_pem().unwrap()).unwrap();
        assert_eq!(read.info().unwrap(), created.info().unwrap());

        let group = openssl::ec::EcGroup::from_curve_name(Nid::SECP384R1).unwrap();
        let ec = PKey::from_ec_key(openssl::ec::EcKey::generate(&group).unwrap()).unwrap();
        let err = AgentCertificate::<B>::from_pem(&certificate_for(&ec, &[(Nid::USERID, "node")]))
            .unwrap_err()
            .to_string();
        assert!(err.contains("expected an RSA key"), "{err}");
    }

    fn agent_certificate_serials_are_random<B: Backend>() {
        let key = agent_key::<B>();
        let serial = |c: &AgentCertificate<B>| {
            X509::from_pem(&c.to_pem().unwrap())
                .unwrap()
                .serial_number()
                .to_bn()
                .unwrap()
        };
        let first = AgentCertificate::<B>::create(&key, "root").unwrap();
        let second = AgentCertificate::<B>::create(&key, "root").unwrap();
        assert_ne!(serial(&first), serial(&second));
        assert!(serial(&first).num_bits() <= 159);
    }

    fn agent_certificate_needs_a_node_id<B: Backend>() {
        assert!(AgentCertificate::<B>::create(&agent_key(), "").is_err());
    }

    fn writes_an_agent_certificate_that_reads_back<B: Backend>() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.cert");
        let certificate = AgentCertificate::<B>::create(&agent_key(), "root").unwrap();
        certificate.write(&path).unwrap();
        assert_eq!(
            CertificateInfo::read::<B>(&path).unwrap(),
            certificate.info().unwrap()
        );
        assert!(certificate.write(&path).is_err());
    }

    crate::backend_tests!(
        rsa_keys_must_meet_the_minimum_size_other_algorithms_pass,
        matches_the_webapp,
        reads_the_node_id_and_the_key_hash,
        subject_uid_is_optional_but_unique,
        rejects_anything_but_one_certificate,
        #[cfg(unix)]
        read_checks_permissions_for_a_public_file,
        creates_agent_certificates,
        reads_agent_certificates,
        agent_certificate_serials_are_random,
        agent_certificate_needs_a_node_id,
        writes_an_agent_certificate_that_reads_back,
    );
}
