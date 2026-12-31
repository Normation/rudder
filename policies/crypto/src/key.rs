// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Keys: the concepts shared by every algorithm, and one module per algorithm.

pub mod rsa;

use std::{fmt, str::FromStr};

use anyhow::{Error, Result, anyhow};
use base64ct::{Base64, Encoding};
use openssl::sha::sha256;

/// SHA-256 of a public key's DER `SubjectPublicKeyInfo`.
///
/// It identifies a key pair whatever the file format, and it is the value used for HTTPS
/// pinning (`curl --pinnedpubkey`, `policy_server_hash`), which is why it displays as
/// `sha256//<base64>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicKeyHash([u8; 32]);

impl PublicKeyHash {
    pub(crate) fn of_spki(spki_der: &[u8]) -> Self {
        Self(sha256(spki_der))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for PublicKeyHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sha256//{}", Base64::encode_string(&self.0))
    }
}

/// Parses the [`fmt::Display`] form, as found in `policy_server_hash` and in
/// `POLICY_SERVER_KEY_HASH`.
impl FromStr for PublicKeyHash {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let encoded = s
            .strip_prefix("sha256//")
            .ok_or_else(|| anyhow!("'{s}' is not a 'sha256//<base64>' key hash"))?;
        let bytes = Base64::decode_vec(encoded)
            .map_err(|_| anyhow!("'{s}' is not a 'sha256//<base64>' key hash"))?;
        let hash = bytes
            .try_into()
            .map_err(|_| anyhow!("'{s}' is not a SHA-256 hash: it is not 32 bytes long"))?;
        Ok(Self(hash))
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn key_hashes_parse_back() {
        let hash = PublicKeyHash([7; 32]);
        assert_eq!(hash.to_string().parse::<PublicKeyHash>().unwrap(), hash);
        for invalid in [
            "",
            "sha256//",
            "md5//M/5JLIweXlkuIDiSl7mrcJ4CPGky6FEJ8h/PZMzo9yM=",
            "sha256//not base64!",
            // 31 bytes
            "sha256//M/5JLIweXlkuIDiSl7mrcJ4CPGky6FEJ8h/PZMzo9w==",
        ] {
            assert!(invalid.parse::<PublicKeyHash>().is_err(), "{invalid}");
        }
    }
}
