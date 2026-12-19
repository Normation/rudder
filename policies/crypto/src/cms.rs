// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! CMS signatures of run reports, in the format agents write today and relayd verifies.
//!
//! The agent signs a report with
//!
//! ```text
//! openssl smime -sign -text -nocerts -signer agent.cert -inkey localhost.priv
//! ```
//!
//! (`compress_and_sign` in `rudder-agent/share/lib/report.sh`,
//! `Format-RudderReportFile.ps1` on Windows), and relayd verifies it with
//! `Pkcs7::verify` (`relay/sources/relayd/src/input.rs`). The result is:
//!
//! - an S/MIME `multipart/signed` message, the report in clear (`-text` adds a
//!   `Content-Type: text/plain` header and turns line endings into CRLF), the signature
//!   detached next to it;
//! - a CMS SignedData of version 1 (what PKCS#7 writes), with SHA-256 and RSA PKCS#1
//!   v1.5;
//! - signed attributes (content type, signing time, message digest, and S/MIME
//!   capabilities with OpenSSL), the signer identified by the issuer and serial number
//!   of its certificate;
//! - no certificate (`-nocerts`): the verifier already knows the node's.
//!
//! The S/MIME framing is the crate's (`smime.rs`), the same for every backend;
//! the backend signs and verifies the detached CMS. [`verify_report`] also reads a
//! signer identified by its subjectKeyIdentifier (`openssl cms -keyid`, SignerInfo
//! version 3), where the PKCS#7 API relayd uses fails to parse. Verifiers must read
//! both before agents sign with `-keyid`, see DESIGN.md.

use anyhow::{Context, Result, bail};

use crate::{backend::Backend, certificate::AgentCertificate, key::rsa::RsaPrivateKey, smime};

/// Signs a report as the agent does, with its key and certificate.
pub fn sign_report<B: Backend>(
    report: &[u8],
    key: &RsaPrivateKey<B>,
    certificate: &AgentCertificate<B>,
) -> Result<Vec<u8>> {
    if !certificate.public_key()?.same_key(&key.public_key()?) {
        bail!("the certificate is not for the signing key");
    }
    let content = smime::canonical_text(report);
    let signature = B::sign_detached(
        &content,
        key.backend_key(),
        certificate.backend_certificate(),
    )
    .context("signing the report")?;
    smime::write_signed(&content, &signature)
}

/// Verifies a report signed by one of `signers`, the known certificates of the node it
/// claims to come from, and returns its content, with CRLF line endings.
///
/// The signer may be identified by issuer and serial number (agents today), or by
/// subjectKeyIdentifier (`-keyid`), which still matches once the certificate is
/// reissued for the same key. As relayd does: certificates in the message are ignored,
/// and the signer certificate is not verified as a chain, as it is pinned by the
/// caller. The message comes from the network: the caller bounds its size.
pub fn verify_report<B: Backend>(
    message: &[u8],
    signers: &[AgentCertificate<B>],
) -> Result<Vec<u8>> {
    let signed = smime::read_signed(message).context("parsing the report")?;
    let signers: Vec<B::Certificate> = signers
        .iter()
        .map(|signer| signer.backend_certificate().clone())
        .collect();
    B::verify_detached(&signed.signature, &signed.content, &signers)
        .context("verifying the report signature")?;
    smime::text_body(&signed.content).context("reading the report")
}

#[cfg(test)]
mod tests {
    use std::{slice, sync::LazyLock};

    use openssl::{
        hash::MessageDigest,
        nid::Nid,
        pkcs7::{Pkcs7, Pkcs7Flags},
        pkey::PKey,
        rsa::Rsa,
        stack::Stack,
        x509::{X509, X509Extension, store::X509StoreBuilder},
    };
    use pretty_assertions::assert_eq;

    use super::*;

    const REPORT: &str = "2026-12-13T10:00:00+00:00 R: @@Common@@control@@rudder@@run@@0@@start\n\
                          2026-12-13T10:00:01+00:00 R: @@Common@@control@@rudder@@run@@0@@end\n";

    // Generating RSA keys is slow: share them between tests and backends.
    static NODE_KEY: LazyLock<Vec<u8>> =
        LazyLock::new(|| Rsa::generate(2048).unwrap().private_key_to_pem().unwrap());
    static OTHER_NODE_KEY: LazyLock<Vec<u8>> =
        LazyLock::new(|| Rsa::generate(2048).unwrap().private_key_to_pem().unwrap());

    struct Node<B: Backend> {
        key: RsaPrivateKey<B>,
        certificate: AgentCertificate<B>,
    }

    fn node<B: Backend>(key: &[u8]) -> Node<B> {
        let key = RsaPrivateKey::<B>::from_pem(key).unwrap();
        let certificate = AgentCertificate::<B>::create(&key, "node").unwrap();
        Node { key, certificate }
    }

    fn fixture_certificate<B: Backend>(name: &str) -> AgentCertificate<B> {
        AgentCertificate::<B>::from_pem(
            &std::fs::read(format!("tests/files/smime/{name}")).unwrap(),
        )
        .unwrap()
    }

    /// What relayd does with a report (`relay/sources/relayd/src/input.rs`).
    fn relayd_verify<B: Backend>(
        message: &[u8],
        certificate: &AgentCertificate<B>,
    ) -> Option<Vec<u8>> {
        let (signature, content) = Pkcs7::from_smime(message).ok()?;
        let mut certificates = Stack::new().unwrap();
        certificates
            .push(X509::from_pem(&certificate.to_pem().unwrap()).unwrap())
            .unwrap();
        let store = X509StoreBuilder::new().unwrap().build();
        let mut report = vec![];
        signature
            .verify(
                &certificates,
                &store,
                content.as_deref(),
                Some(&mut report),
                Pkcs7Flags::NOINTERN | Pkcs7Flags::NOVERIFY | Pkcs7Flags::TEXT,
            )
            .ok()?;
        Some(report)
    }

    /// `openssl smime -sign -text -nocerts`, as the agent signs.
    fn agent_sign<B: Backend>(report: &[u8], node: &Node<B>) -> Vec<u8> {
        let flags = Pkcs7Flags::TEXT | Pkcs7Flags::NOCERTS | Pkcs7Flags::DETACHED;
        let key = PKey::private_key_from_pem(&node.key.private_key_pem().unwrap()).unwrap();
        let certificate = X509::from_pem(&node.certificate.to_pem().unwrap()).unwrap();
        Pkcs7::sign(&certificate, &key, &Stack::new().unwrap(), report, flags)
            .unwrap()
            .to_smime(report, flags)
            .unwrap()
    }

    fn signs_reports_that_verify<B: Backend>() {
        let (node, other) = (node::<B>(&NODE_KEY), node::<B>(&OTHER_NODE_KEY));
        let signed = sign_report(REPORT.as_bytes(), &node.key, &node.certificate).unwrap();
        assert_eq!(
            verify_report(&signed, slice::from_ref(&node.certificate)).unwrap(),
            REPORT.replace('\n', "\r\n").as_bytes()
        );
        // During a rotation, the node has several known certificates.
        assert!(
            verify_report(
                &signed,
                &[other.certificate.clone(), node.certificate.clone()]
            )
            .is_ok()
        );
        assert!(verify_report(&signed, slice::from_ref(&other.certificate)).is_err());
        assert!(verify_report::<B>(&signed, &[]).is_err());
    }

    fn writes_what_the_agent_writes<B: Backend>() {
        let node = node::<B>(&NODE_KEY);
        let signed = sign_report(REPORT.as_bytes(), &node.key, &node.certificate).unwrap();
        let text = String::from_utf8_lossy(&signed);
        assert!(
            text.contains(
                r#"Content-Type: multipart/signed; protocol="application/x-pkcs7-signature"; micalg="sha-256";"#
            ),
            "{text}"
        );
        assert!(text.contains("\nContent-Type: text/plain\r\n\r\n2026-12-13T10:00:00"));
        let (signature, content) = Pkcs7::from_smime(&signed).unwrap();
        assert!(content.is_some(), "detached");
        assert!(
            signature.signed().unwrap().certificates().is_none(),
            "-nocerts"
        );
        // What relayd does today accepts it.
        assert_eq!(
            relayd_verify(&signed, &node.certificate).unwrap(),
            REPORT.replace('\n', "\r\n").as_bytes()
        );
    }

    /// Every line ending OpenSSL handles its own way, and lines around its 1023-byte
    /// reads: what relayd accepts, and only that, verifies, with the same content.
    fn reads_text_as_openssl_does<B: Backend>() {
        let node = node::<B>(&NODE_KEY);
        let long = "x".repeat(1022);
        for (report, verifies) in [
            // A NUL byte: OpenSSL reads lines in C strings.
            ("a\0b\n".to_string(), true),
            (String::new(), true),
            ("a".to_string(), true),
            ("a\r\nb".to_string(), true),
            ("a\rb\n\r\n\n".to_string(), true),
            ("a\r\r\n--\n----\n".to_string(), true),
            (format!("{long}\nend\n"), true),
            // Canonical, the last line is 1022 bytes and a CRLF: its CR is read alone at
            // the end of 1023 bytes.
            (format!("{long}\n"), true),
            (format!("{long}x\r\n{long}"), true),
            ("y".repeat(3000), true),
        ] {
            let report = report.as_bytes();
            let by_agent = agent_sign(report, &node);
            let by_crate = sign_report(report, &node.key, &node.certificate).unwrap();
            for message in [by_agent, by_crate] {
                let relayd = relayd_verify(&message, &node.certificate);
                assert_eq!(relayd.is_some(), verifies, "{report:?}");
                assert_eq!(
                    verify_report(&message, slice::from_ref(&node.certificate)).ok(),
                    relayd,
                    "{report:?}"
                );
            }
        }
    }

    fn verifies_reports_signed_by_the_agent<B: Backend>() {
        // Signed by `openssl smime` (see relayd's `tests/files/smime/README`).
        let signed = std::fs::read("tests/files/smime/normal.signed").unwrap();
        let certificate = fixture_certificate::<B>("e745a140-40bc-4b86-b6dc-084488fc906b.cert");
        assert_eq!(
            verify_report(&signed, slice::from_ref(&certificate)).unwrap(),
            std::fs::read("tests/files/smime/normal.log").unwrap()
        );
        // Reissued for the same key: the issuer and serial number no longer match.
        let reissued = fixture_certificate::<B>("e745a140-40bc-4b86-b6dc-084488fc906b-other.cert");
        assert!(verify_report(&signed, &[reissued]).is_err());
        let other = node::<B>(&OTHER_NODE_KEY);
        assert!(verify_report(&signed, &[other.certificate]).is_err());
        // The same signature, next to a modified report.
        let modified = std::fs::read("tests/files/smime/normal-diff.signed").unwrap();
        assert!(verify_report(&modified, &[certificate]).is_err());
    }

    fn verifies_reports_whose_signer_is_identified_by_key<B: Backend>() {
        // Signed by `openssl cms -keyid` (see `tests/files/smime/README`).
        let signed = std::fs::read("tests/files/smime/normal-keyid.signed").unwrap();
        let report = std::fs::read("tests/files/smime/normal.log").unwrap();
        // The subjectKeyIdentifier still matches once the certificate is reissued.
        for certificate in [
            "e745a140-40bc-4b86-b6dc-084488fc906b.cert",
            "e745a140-40bc-4b86-b6dc-084488fc906b-other.cert",
        ] {
            assert_eq!(
                verify_report(&signed, &[fixture_certificate::<B>(certificate)]).unwrap(),
                report
            );
        }
        let other = node::<B>(&OTHER_NODE_KEY);
        assert!(verify_report(&signed, &[other.certificate]).is_err());
        // What relayd does today.
        assert!(Pkcs7::from_smime(&signed).is_err());
    }

    /// A certificate for `OTHER_NODE_KEY` that names the signer of `certificate` in
    /// every way a signature can: issuer, serial number and subjectKeyIdentifier.
    fn impostor<B: Backend>(certificate: &AgentCertificate<B>) -> AgentCertificate<B> {
        let original = X509::from_pem(&certificate.to_pem().unwrap()).unwrap();
        let key = PKey::private_key_from_pem(&OTHER_NODE_KEY).unwrap();
        let key_id = original
            .subject_key_id()
            .unwrap()
            .as_slice()
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        let mut builder = X509::builder().unwrap();
        builder.set_version(2).unwrap();
        builder.set_serial_number(original.serial_number()).unwrap();
        builder.set_subject_name(original.subject_name()).unwrap();
        builder.set_issuer_name(original.issuer_name()).unwrap();
        builder.set_not_before(original.not_before()).unwrap();
        builder.set_not_after(original.not_after()).unwrap();
        builder.set_pubkey(&key).unwrap();
        #[allow(deprecated)]
        let ski = X509Extension::new_nid(None, None, Nid::SUBJECT_KEY_IDENTIFIER, &key_id).unwrap();
        builder.append_extension(ski).unwrap();
        builder.sign(&key, MessageDigest::sha256()).unwrap();
        AgentCertificate::<B>::from_pem(&builder.build().to_pem().unwrap()).unwrap()
    }

    /// The signer is found by what the signature names, but only its key verifies it.
    fn refuses_a_certificate_that_only_names_the_signer<B: Backend>() {
        let node = node::<B>(&NODE_KEY);
        let signed = sign_report(REPORT.as_bytes(), &node.key, &node.certificate).unwrap();
        let forged = impostor(&node.certificate);
        assert!(verify_report(&signed, &[forged]).is_err());

        let signed = std::fs::read("tests/files/smime/normal-keyid.signed").unwrap();
        let certificate = fixture_certificate::<B>("e745a140-40bc-4b86-b6dc-084488fc906b.cert");
        let forged = impostor(&certificate);
        assert!(verify_report(&signed, &[forged]).is_err());
        // The same message verifies with the real certificate.
        assert!(verify_report(&signed, &[certificate]).is_ok());
    }

    fn refuses_a_certificate_for_another_key<B: Backend>() {
        let (node, other) = (node::<B>(&NODE_KEY), node::<B>(&OTHER_NODE_KEY));
        let err = sign_report(REPORT.as_bytes(), &node.key, &other.certificate)
            .unwrap_err()
            .to_string();
        assert!(err.contains("not for the signing key"), "{err}");
    }

    fn refuses_a_signature_without_content<B: Backend>() {
        let node = node::<B>(&NODE_KEY);
        let flags = Pkcs7Flags::TEXT | Pkcs7Flags::NOCERTS;
        let key = PKey::private_key_from_pem(&NODE_KEY).unwrap();
        let certificate = X509::from_pem(&node.certificate.to_pem().unwrap()).unwrap();
        let attached = Pkcs7::sign(
            &certificate,
            &key,
            &Stack::new().unwrap(),
            REPORT.as_bytes(),
            flags,
        )
        .unwrap();
        // Content inside the signature, rather than next to it: not the agent's format.
        let message = attached.to_smime(REPORT.as_bytes(), flags).unwrap();
        let err = format!(
            "{:#}",
            verify_report(&message, slice::from_ref(&node.certificate)).unwrap_err()
        );
        assert!(err.contains("no content"), "{err}");
    }

    crate::backend_tests!(
        signs_reports_that_verify,
        writes_what_the_agent_writes,
        reads_text_as_openssl_does,
        verifies_reports_signed_by_the_agent,
        verifies_reports_whose_signer_is_identified_by_key,
        refuses_a_certificate_that_only_names_the_signer,
        refuses_a_certificate_for_another_key,
        refuses_a_signature_without_content,
    );
}
