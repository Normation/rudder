// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use skip_bom::{BomType, BomsBytesTest};
use std::borrow::Cow;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("Invalid UTF8: {0}")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("Invalid UTF16: {0}")]
    InvalidUtf16(#[from] std::char::DecodeUtf16Error),
    #[error("Invalid UTF16: missing byte")]
    IncompleteUtf16,
    #[error("Unsupported encoding: {0:?}")]
    Unsupported(BomType),
}

/// Decode UTF-8 (with or without a BOM) or UTF-16LE with a BOM.
pub fn decode(bytes: &[u8]) -> Result<Cow<'_, str>, DecodeError> {
    let (bom, bytes) = match BomType::try_find_bytes_bom(bytes, BomType::all()) {
        BomsBytesTest::Complete {
            bom_type,
            additional_bytes,
        } => (bom_type, additional_bytes),
        BomsBytesTest::Incomplete => (None, bytes),
    };
    match bom {
        None | Some(BomType::UTF8) => Ok(Cow::Borrowed(str::from_utf8(bytes)?)),
        Some(BomType::UTF16LE) => {
            let (pairs, []) = bytes.as_chunks::<2>() else {
                return Err(DecodeError::IncompleteUtf16);
            };
            let units = pairs.iter().copied().map(u16::from_le_bytes);
            Ok(Cow::Owned(
                char::decode_utf16(units).collect::<Result<String, _>>()?,
            ))
        }
        Some(other) => Err(DecodeError::Unsupported(other)),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encoding {
    Utf8,
    Utf8WithBom,
    Utf16LeWithBom,
}

pub fn encode(text: &str, encoding: Encoding) -> Cow<'_, [u8]> {
    match encoding {
        Encoding::Utf8 => Cow::Borrowed(text.as_bytes()),
        Encoding::Utf8WithBom => Cow::Owned([b"\xef\xbb\xbf".as_slice(), text.as_bytes()].concat()),
        Encoding::Utf16LeWithBom => Cow::Owned(
            [0xff, 0xfe]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_encodings() {
        let text = "# éoùçà\n";
        for (encoding, bytes) in [
            (
                Encoding::Utf8,
                include_bytes!("test/utf8-nobom.txt").as_slice(),
            ),
            (
                Encoding::Utf8WithBom,
                include_bytes!("test/utf8-bom.txt").as_slice(),
            ),
            (
                Encoding::Utf16LeWithBom,
                include_bytes!("test/utf16-bom.txt").as_slice(),
            ),
        ] {
            assert_eq!(encode(text, encoding).as_ref(), bytes);
            assert_eq!(decode(bytes).unwrap(), text);
        }
        assert!(decode(include_bytes!("test/utf16-nobom.txt")).is_err());
    }

    #[test]
    fn short_utf8_inputs() {
        for text in ["", "a", "+"] {
            assert_eq!(decode(text.as_bytes()).unwrap(), text);
        }
    }
}
