// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use crate::{AgentState, Output, OutputArgs, ServerAuthentication};
use anyhow::{Context, Result, bail};
use rudder_crypto::{
    identity::{
        self, DerivedFileOutcome, IdentityFiles, IdentityReport, PrivateKeyOutcome, ReplaceReason,
    },
    key::rsa::RsaPrivateKey,
};
use std::process::ExitCode;

pub fn run(state: &AgentState, args: &OutputArgs) -> Result<ExitCode> {
    let out = Output::new(args);
    let Some(report) = setup(state)? else {
        out.msg("Certificates are validated by a CA: they are managed by the user, nothing to do");
        return Ok(ExitCode::SUCCESS);
    };
    out.ok(&format!(
        "Private key {}",
        describe_private_key(&report.private_key)
    ));
    if let Some(public_key) = &report.public_key {
        out.ok(&format!("Public key {}", describe_derived_file(public_key)));
    }
    out.ok(&format!(
        "Certificate {}",
        describe_derived_file(&report.certificate)
    ));
    Ok(ExitCode::SUCCESS)
}

/// `None` when the files are managed by the user.
fn setup(state: &AgentState) -> Result<Option<IdentityReport>> {
    if cfg!(windows) {
        bail!("Not supported on Windows yet: the private key would not be protected by an ACL");
    }
    let node_id = state
        .node_id()
        .load()?
        .context("No node id configured, please run 'rudder agent check' and retry")?;
    // Same as `agent check`: the user may have replaced the agent certificate
    if let ServerAuthentication::CaValidated(_) = state.security_settings()?.server_authentication {
        return Ok(None);
    }
    let files = IdentityFiles {
        private_key: state.paths.agent_key.clone(),
        public_key: state.paths.agent_public_key.clone(),
        certificate: state.paths.agent_cert.clone(),
    };
    if files.private_key.try_exists()? {
        RsaPrivateKey::remove_legacy_passphrase(&files.private_key)?;
    }
    identity::ensure(&files, &node_id.to_string()).map(Some)
}

fn describe_private_key(outcome: &PrivateKeyOutcome) -> &'static str {
    match outcome {
        PrivateKeyOutcome::Kept => "unchanged",
        PrivateKeyOutcome::Created => {
            "created: the node has a new identity, \
             send it to the server with 'rudder agent inventory'"
        }
        PrivateKeyOutcome::PermissionsFixed => {
            "permissions fixed: other users could read it, and may have copied it"
        }
    }
}

fn describe_derived_file(outcome: &DerivedFileOutcome) -> String {
    match outcome {
        DerivedFileOutcome::Kept => "unchanged".to_string(),
        DerivedFileOutcome::Created => "created".to_string(),
        DerivedFileOutcome::Replaced(reason) => match reason {
            ReplaceReason::Invalid(error) => format!("replaced: {error}"),
            ReplaceReason::KeyMismatch => "replaced: it was made for another key".to_string(),
            ReplaceReason::NodeIdMismatch => "replaced: it was made for another node".to_string(),
        },
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::tests::new_node;
    use super::*;
    use openssl::{rsa::Rsa, symm::Cipher};
    use rudder_commons::fs::atomic_write_private;
    use std::fs;

    #[test]
    fn creates_the_identity_then_keeps_it() {
        let (_dir, state) = new_node();
        assert_eq!(
            setup(&state).unwrap(),
            Some(IdentityReport {
                private_key: PrivateKeyOutcome::Created,
                public_key: Some(DerivedFileOutcome::Created),
                certificate: DerivedFileOutcome::Created,
            })
        );
        assert_eq!(
            setup(&state).unwrap(),
            Some(IdentityReport {
                private_key: PrivateKeyOutcome::Kept,
                public_key: Some(DerivedFileOutcome::Kept),
                certificate: DerivedFileOutcome::Kept,
            })
        );
    }

    #[test]
    fn keeps_a_key_with_a_legacy_passphrase() {
        let (_dir, state) = new_node();
        let encrypted = Rsa::generate(2048)
            .unwrap()
            .private_key_to_pem_passphrase(Cipher::aes_256_cbc(), b"Cfengine passphrase")
            .unwrap();
        atomic_write_private(&state.paths.agent_key, &encrypted).unwrap();
        let report = setup(&state).unwrap().unwrap();
        assert_eq!(report.private_key, PrivateKeyOutcome::Kept);
        RsaPrivateKey::read(&state.paths.agent_key).unwrap();
    }

    #[test]
    fn leaves_user_certificates_untouched() {
        let (_dir, state) = new_node();
        fs::write(&state.paths.agent_conf, "cert_validation=true").unwrap();
        fs::write(&state.paths.agent_cert, "from the user").unwrap();
        assert_eq!(setup(&state).unwrap(), None);
        assert_eq!(
            fs::read_to_string(&state.paths.agent_cert).unwrap(),
            "from the user"
        );
        assert!(!state.paths.agent_key.exists());
    }

    #[test]
    fn creates_nothing_without_a_node_id() {
        let (dir, state) = new_node();
        fs::remove_file(&state.paths.node_id).unwrap();
        assert!(setup(&state).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
