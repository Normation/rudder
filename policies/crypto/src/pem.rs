// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! PEM framing shared by keys and certificates.

use anyhow::{Result, anyhow, bail};

/// Label of the only PEM block of `pem`, which must open it.
///
/// OpenSSL reads the first block it accepts and skips the rest of the file, so a file
/// could hold more than what was checked: a private key after a public one would be
/// read as public, and its permissions checked as such. One block, on the first line,
/// leaves nothing for parsers to disagree on.
pub(crate) fn single_label(pem: &[u8]) -> Result<&[u8]> {
    let mut lines = pem
        .split(|&b| b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let first_line = lines.next().unwrap_or_default();
    let label = first_line
        .strip_prefix(b"-----BEGIN ")
        .and_then(|l| l.strip_suffix(b"-----"))
        .ok_or_else(|| anyhow!("not PEM: it does not start with a BEGIN line"))?;
    if lines.any(|line| line.starts_with(b"-----BEGIN")) {
        bail!("the file holds more than one PEM block");
    }
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_label_of_a_single_block() {
        for pem in [
            &b"-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n"[..],
            b"-----BEGIN CERTIFICATE-----\r\nMIIB\r\n-----END CERTIFICATE-----\r\n",
            b"-----BEGIN CERTIFICATE-----",
        ] {
            assert_eq!(single_label(pem).unwrap(), b"CERTIFICATE");
        }
    }

    #[test]
    fn rejects_anything_but_a_single_leading_block() {
        let block = "-----BEGIN PUBLIC KEY-----\nMIIB\n-----END PUBLIC KEY-----\n";
        for pem in [
            String::new(),
            format!("\n{block}"),
            format!("junk\n{block}"),
            format!("{block}{block}"),
            // OpenSSL skips a malformed BEGIN line and reads the next block.
            format!("{block}-----BEGIN PRIVATE KEY\n{block}"),
        ] {
            assert!(single_label(pem.as_bytes()).is_err(), "{pem:?}");
        }
    }
}
