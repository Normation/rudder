// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! The traditional OpenSSL encryption of PEM private keys (RFC 1421 headers), which
//! no RustCrypto crate reads: how CFEngine (DES-EDE3-CBC) and the Windows agent before
//! OpenSSL 3 (`openssl genrsa -aes256`) encrypted the agent key.
//!
//! ```text
//! -----BEGIN RSA PRIVATE KEY-----
//! Proc-Type: 4,ENCRYPTED
//! DEK-Info: DES-EDE3-CBC,<IV in hex>
//!
//! <base64>
//! -----END RSA PRIVATE KEY-----
//! ```
//!
//! The key is `EVP_BytesToKey` with MD5 and one iteration, salted with the first 8
//! bytes of the IV. Only read, to remove a legacy passphrase: never written.

use aes::{Aes128, Aes192, Aes256};
use anyhow::{Context, Result, anyhow, bail};
use base64ct::{Base64, Encoding};
use cbc::{
    Decryptor,
    cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7},
};
use des::TdesEde3;
use md5::{Digest, Md5};
use zeroize::Zeroizing;

/// Whether `pem` has a `Proc-Type: 4,ENCRYPTED` header.
pub(super) fn is_encrypted(pem: &[u8]) -> bool {
    matches!(parse(pem), Ok(Encrypted { .. }))
}

/// The DER key of an encrypted `pem`, decrypted with `passphrase`.
pub(super) fn decrypt(pem: &[u8], passphrase: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let Encrypted {
        cipher,
        iv,
        ciphertext,
    } = parse(pem)?;
    let mut buf = Zeroizing::new(ciphertext);
    let key = bytes_to_key(passphrase, &iv[..8], cipher.key_len());
    let plaintext = match cipher {
        Cipher::DesEde3 => decrypt_with::<TdesEde3>(&key, &iv, &mut buf),
        Cipher::Aes128 => decrypt_with::<Aes128>(&key, &iv, &mut buf),
        Cipher::Aes192 => decrypt_with::<Aes192>(&key, &iv, &mut buf),
        Cipher::Aes256 => decrypt_with::<Aes256>(&key, &iv, &mut buf),
    }
    // A wrong passphrase almost always ends in bad padding.
    .context("decrypting the key: wrong passphrase")?;
    Ok(Zeroizing::new(plaintext.to_vec()))
}

fn decrypt_with<'a, C>(key: &[u8], iv: &[u8], buf: &'a mut [u8]) -> Result<&'a [u8]>
where
    Decryptor<C>: KeyIvInit + BlockModeDecrypt,
    C: cbc::cipher::BlockCipherDecrypt,
{
    Decryptor::<C>::new_from_slices(key, iv)
        .map_err(|_| anyhow!("invalid key or IV length"))?
        .decrypt_padded::<Pkcs7>(buf)
        .map_err(|_| anyhow!("invalid padding"))
}

#[derive(Debug, Clone, Copy)]
enum Cipher {
    DesEde3,
    Aes128,
    Aes192,
    Aes256,
}

impl Cipher {
    fn from_name(name: &str) -> Result<Self> {
        Ok(match name {
            "DES-EDE3-CBC" => Self::DesEde3,
            "AES-128-CBC" => Self::Aes128,
            "AES-192-CBC" => Self::Aes192,
            "AES-256-CBC" => Self::Aes256,
            other => bail!("unsupported PEM encryption '{other}'"),
        })
    }

    fn key_len(self) -> usize {
        match self {
            Self::DesEde3 | Self::Aes192 => 24,
            Self::Aes128 => 16,
            Self::Aes256 => 32,
        }
    }

    fn iv_len(self) -> usize {
        match self {
            Self::DesEde3 => 8,
            Self::Aes128 | Self::Aes192 | Self::Aes256 => 16,
        }
    }
}

struct Encrypted {
    cipher: Cipher,
    iv: Vec<u8>,
    ciphertext: Vec<u8>,
}

/// The headers and body of a single encrypted PEM block, whose framing the crate has
/// already checked.
fn parse(pem: &[u8]) -> Result<Encrypted> {
    let text = std::str::from_utf8(pem).context("the PEM file is not text")?;
    let mut lines = text.lines().skip(1);
    if lines.next().map(str::trim_end) != Some("Proc-Type: 4,ENCRYPTED") {
        bail!("not an encrypted PEM key");
    }
    let dek_info = lines
        .next()
        .and_then(|line| line.trim_end().strip_prefix("DEK-Info: "))
        .ok_or_else(|| anyhow!("missing DEK-Info header"))?;
    let (name, iv) = dek_info
        .split_once(',')
        .ok_or_else(|| anyhow!("malformed DEK-Info header"))?;
    let cipher = Cipher::from_name(name)?;
    let iv = decode_hex(iv).context("malformed DEK-Info IV")?;
    if iv.len() != cipher.iv_len() {
        bail!(
            "the DEK-Info IV is {} bytes long, expected {}",
            iv.len(),
            cipher.iv_len()
        );
    }
    if lines.next().map(str::trim_end) != Some("") {
        bail!("missing empty line after the PEM headers");
    }
    let mut body = String::new();
    for line in lines {
        let line = line.trim_end();
        if line.starts_with("-----END ") {
            return Ok(Encrypted {
                cipher,
                iv,
                ciphertext: Base64::decode_vec(&body)?,
            });
        }
        body.push_str(line);
    }
    bail!("missing PEM END line")
}

fn decode_hex(hex: &str) -> Result<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        bail!("odd number of hex digits");
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            Ok(u8::from_str_radix(
                hex.get(i..i + 2).context("not hex")?,
                16,
            )?)
        })
        .collect()
}

/// `EVP_BytesToKey(cipher, MD5, salt, passphrase, count = 1)`, the key only.
fn bytes_to_key(passphrase: &[u8], salt: &[u8], len: usize) -> Zeroizing<Vec<u8>> {
    let mut key = Zeroizing::new(Vec::with_capacity(len + 16));
    let mut previous: Option<[u8; 16]> = None;
    while key.len() < len {
        let mut hasher = Md5::new();
        if let Some(previous) = previous {
            hasher.update(previous);
        }
        hasher.update(passphrase);
        hasher.update(salt);
        let block: [u8; 16] = hasher.finalize().into();
        key.extend_from_slice(&block);
        previous = Some(block);
    }
    key.truncate(len);
    key
}
