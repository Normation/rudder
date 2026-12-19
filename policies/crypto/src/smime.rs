// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! S/MIME `multipart/signed` framing, as OpenSSL writes and reads it
//! (`SMIME_write_PKCS7`, `SMIME_read_CMS`, in `crypto/asn1/asn_mime.c`), with the text
//! canonicalization of `-text`. The same for every backend, which only signs and
//! verifies bytes.
//!
//! OpenSSL handles text line by line, a "line" being what `BIO_gets` returns with its
//! 1024-byte buffer: up to a `\n`, or 1023 bytes. Every line loses its trailing CRs
//! and LFs, and lines that had a `\n` are joined by CRLF. That rule is followed here
//! to the 1023-byte reads, so that this reads and writes what OpenSSL does; the tests
//! compare both on line endings and long lines.

use anyhow::{Context, Result, anyhow, bail};
use base64ct::{Base64, Encoding};

/// `BIO_gets` with OpenSSL's `MAX_SMLEN` buffer of 1024 bytes.
const MAX_LINE: usize = 1023;

/// `-text`: what is signed for a text `report`.
pub(crate) fn canonical_text(report: &[u8]) -> Vec<u8> {
    let mut out = b"Content-Type: text/plain\r\n\r\n".to_vec();
    // `SMIME_crlf_copy`
    for line in lines(report) {
        let (line, eol) = strip_eol(line);
        out.extend_from_slice(line);
        if eol {
            out.extend_from_slice(b"\r\n");
        }
    }
    out
}

/// The lines of `text`, as `BIO_gets` cuts them.
fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let max = rest.len().min(MAX_LINE);
        let len = rest[..max]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(max, |i| i + 1);
        let (line, tail) = rest.split_at(len);
        rest = tail;
        Some(line)
    })
}

/// The line without its trailing CRs and LFs, and whether it had a LF.
fn strip_eol(line: &[u8]) -> (&[u8], bool) {
    let mut len = line.len();
    let mut eol = false;
    while len > 0 {
        match line[len - 1] {
            b'\n' => eol = true,
            b'\r' => {}
            _ => break,
        }
        len -= 1;
    }
    (&line[..len], eol)
}

/// A detached signature next to its content, as `SMIME_write_PKCS7` writes it, with a
/// random boundary. `content` is written as is: it is already canonical.
pub(crate) fn write_signed(content: &[u8], signature: &[u8]) -> Result<Vec<u8>> {
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|e| anyhow!("drawing a MIME boundary: {e}"))?;
    let boundary: String = random
        .iter()
        .map(|b| char::from(b"0123456789ABCDEF"[usize::from(b & 0xf)]))
        .collect();
    let mut out = format!(
        "MIME-Version: 1.0\n\
         Content-Type: multipart/signed; protocol=\"application/x-pkcs7-signature\"; \
         micalg=\"sha-256\"; boundary=\"----{boundary}\"\n\n\
         This is an S/MIME signed message\n\n\
         ------{boundary}\n"
    )
    .into_bytes();
    out.extend_from_slice(content);
    out.extend_from_slice(
        format!(
            "\n------{boundary}\n\
             Content-Type: application/x-pkcs7-signature; name=\"smime.p7s\"\n\
             Content-Transfer-Encoding: base64\n\
             Content-Disposition: attachment; filename=\"smime.p7s\"\n\n"
        )
        .as_bytes(),
    );
    let encoded = Base64::encode_string(signature);
    for chunk in encoded.as_bytes().chunks(64) {
        out.extend_from_slice(chunk);
        out.push(b'\n');
    }
    out.extend_from_slice(format!("\n------{boundary}--\n\n").as_bytes());
    Ok(out)
}

/// What [`read_signed`] finds in a message.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Signed {
    /// The first part, headers included: what the signature covers.
    pub(crate) content: Vec<u8>,
    /// The second part, decoded: a DER CMS SignedData.
    pub(crate) signature: Vec<u8>,
}

/// Reads a `multipart/signed` message as `SMIME_read_CMS` does: the parts are text,
/// their line endings made CRLF.
pub(crate) fn read_signed(message: &[u8]) -> Result<Signed> {
    let (headers, _) = parse_headers(message)?;
    let content_type =
        find(&headers, "content-type").ok_or_else(|| anyhow!("the message has no content type"))?;
    if content_type.value != "multipart/signed" {
        bail!(
            "the report has no content next to its signature: the message is \
             '{}', not 'multipart/signed'",
            content_type.value
        );
    }
    let boundary = content_type
        .param("boundary")
        .ok_or_else(|| anyhow!("the multipart message has no boundary"))?;
    let [content, signature] = <[Vec<u8>; 2]>::try_from(split_parts(message, boundary.as_bytes())?)
        .map_err(|parts| anyhow!("expected 2 parts in the message, found {}", parts.len()))?;

    let (headers, body) = parse_headers(&signature)?;
    match find(&headers, "content-type").map(|h| h.value.as_str()) {
        Some("application/x-pkcs7-signature" | "application/pkcs7-signature") => {}
        other => bail!(
            "the second part is not a signature, but '{}'",
            other.unwrap_or("")
        ),
    }
    let encoded: Vec<u8> = body
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let signature = Base64::decode_vec(std::str::from_utf8(&encoded)?)
        .map_err(|e| anyhow!("decoding the signature: {e}"))?;
    Ok(Signed { content, signature })
}

/// The parts between `--<boundary>` lines, with CRLF line endings (`multi_split`).
fn split_parts(message: &[u8], boundary: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut parts = vec![];
    let mut part: Option<Vec<u8>> = None;
    let mut in_part = false;
    let mut first = false;
    let mut eol = false;
    for line in lines(message) {
        match boundary_kind(line, boundary) {
            Some(Boundary::Next) => {
                first = true;
                in_part = true;
            }
            Some(Boundary::End) => {
                parts.push(part.ok_or_else(|| anyhow!("empty MIME part"))?);
                return Ok(parts);
            }
            None if in_part => {
                let (line, next_eol) = strip_eol(line);
                if first {
                    first = false;
                    parts.extend(part.take());
                    part = Some(vec![]);
                } else if eol {
                    part.as_mut()
                        .expect("set by the first line")
                        .extend_from_slice(b"\r\n");
                }
                eol = next_eol;
                part.as_mut()
                    .expect("set by the first line")
                    .extend_from_slice(line);
            }
            None => {}
        }
    }
    bail!("the multipart message has no closing boundary")
}

enum Boundary {
    Next,
    End,
}

/// `mime_bound_check`: a line starting with `--<boundary>`, then `--` for the last.
fn boundary_kind(line: &[u8], boundary: &[u8]) -> Option<Boundary> {
    let rest = line.strip_prefix(b"--")?.strip_prefix(boundary)?;
    Some(if rest.starts_with(b"--") {
        Boundary::End
    } else {
        Boundary::Next
    })
}

/// `SMIME_text`: the body of canonical text content, without its `text/plain` header.
pub(crate) fn text_body(content: &[u8]) -> Result<Vec<u8>> {
    let (headers, body) = parse_headers(content)?;
    match find(&headers, "content-type") {
        Some(header) if header.value == "text/plain" => Ok(body.to_vec()),
        Some(header) => bail!("the report is '{}', not 'text/plain'", header.value),
        None => bail!("the report has no content type"),
    }
}

/// A MIME header: the name and value lowercase (as OpenSSL compares them), the
/// parameters with their names lowercase.
struct Header {
    name: String,
    value: String,
    params: Vec<(String, String)>,
}

impl Header {
    fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

fn find<'a>(headers: &'a [Header], name: &str) -> Option<&'a Header> {
    headers.iter().find(|h| h.name == name)
}

/// The headers of `text`, up to the first empty line, and what follows it. Folded
/// lines are joined; quoted parameter values may hold `;`. Comments are not supported.
fn parse_headers(text: &[u8]) -> Result<(Vec<Header>, &[u8])> {
    let mut unfolded: Vec<String> = vec![];
    let mut offset = 0;
    for line in text.split_inclusive(|&b| b == b'\n') {
        offset += line.len();
        let line = std::str::from_utf8(strip_eol(line).0).context("MIME headers are not text")?;
        if line.is_empty() {
            return Ok((
                unfolded
                    .iter()
                    .map(|l| parse_header(l))
                    .collect::<Result<_>>()?,
                &text[offset..],
            ));
        }
        match unfolded.last_mut() {
            Some(previous) if line.starts_with([' ', '\t']) => previous.push_str(line),
            _ => unfolded.push(line.to_string()),
        }
    }
    bail!("the MIME headers do not end with an empty line")
}

fn parse_header(line: &str) -> Result<Header> {
    let (name, rest) = line
        .split_once(':')
        .ok_or_else(|| anyhow!("malformed MIME header '{line}'"))?;
    let mut fields = split_unquoted(rest).into_iter();
    let value = fields
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let params = fields
        .filter_map(|field| {
            let (name, value) = field.split_once('=')?;
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            Some((name.trim().to_ascii_lowercase(), value.to_string()))
        })
        .collect();
    Ok(Header {
        name: name.trim().to_ascii_lowercase(),
        value,
        params,
    })
}

/// `s` split on the `;` outside double quotes.
fn split_unquoted(s: &str) -> Vec<&str> {
    let mut fields = vec![];
    let mut start = 0;
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                fields.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    fields.push(&s[start..]);
    fields
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn canonical_text_is_crlf_text() {
        for (input, expected) in [
            (&b""[..], &b""[..]),
            (b"a", b"a"),
            (b"a\nb\n", b"a\r\nb\r\n"),
            (b"a\r\nb", b"a\r\nb"),
            (b"a\r\r\n\n", b"a\r\n\r\n"),
            (b"a\rb\n", b"a\rb\r\n"),
        ] {
            let mut want = b"Content-Type: text/plain\r\n\r\n".to_vec();
            want.extend_from_slice(expected);
            assert_eq!(canonical_text(input), want, "{input:?}");
        }
    }

    #[test]
    fn reads_what_it_writes() {
        let content = canonical_text(b"line\n\n--not a boundary\nlast");
        let signature = vec![0x30u8; 100];
        let message = write_signed(&content, &signature).unwrap();
        assert_eq!(
            read_signed(&message).unwrap(),
            Signed {
                content: content.clone(),
                signature
            }
        );
        assert_eq!(
            text_body(&content).unwrap(),
            b"line\r\n\r\n--not a boundary\r\nlast"
        );
    }

    #[test]
    fn parses_headers_as_openssl_compares_them() {
        let (headers, body) = parse_headers(
            b"Content-Type: Multipart/Signed;\r\n boundary=\"a;B\"; Micalg=sha-256\r\n\r\nbody",
        )
        .unwrap();
        let header = find(&headers, "content-type").unwrap();
        assert_eq!(header.value, "multipart/signed");
        assert_eq!(header.param("boundary"), Some("a;B"));
        assert_eq!(header.param("micalg"), Some("sha-256"));
        assert_eq!(body, b"body");
    }

    #[test]
    fn refuses_what_is_not_a_signed_report() {
        let content = canonical_text(b"report\n");
        let message = write_signed(&content, b"signature").unwrap();
        let truncated = &message[..message.len() - 20];
        for message in [&b""[..], b"no headers", truncated] {
            assert!(read_signed(message).is_err());
        }
        assert!(text_body(b"Content-Type: text/html\r\n\r\nreport").is_err());
    }
}
