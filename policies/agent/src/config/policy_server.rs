// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub enum Host {
    Name(String),
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr),
}

// taken from https://github.com/pop-os/hostname-validator/tree/master
// // Copyright 2018-2022 System76 <info@system76.com>
// SPDX-License-Identifier: MIT
pub fn is_valid_hostname(hostname: &str) -> bool {
    fn is_valid_char(byte: u8) -> bool {
        byte.is_ascii_lowercase()
            || byte.is_ascii_uppercase()
            || byte.is_ascii_digit()
            || byte == b'-'
            || byte == b'.'
    }

    !(hostname.bytes().any(|byte| !is_valid_char(byte))
        || hostname.split('.').any(|label| {
            label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
        })
        || hostname.is_empty()
        || hostname.len() > 253)
}

impl FromStr for Host {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> std::prelude::v1::Result<Self, Self::Err> {
        if let Ok(ipv6) = s.parse::<Ipv6Addr>() {
            return Ok(Host::Ipv6(ipv6));
        }
        if let Ok(ipv4) = s.parse::<Ipv4Addr>() {
            return Ok(Host::Ipv4(ipv4));
        }
        // Validate that it is a correct hostname and not a broken address
        if is_valid_hostname(s) {
            return Ok(Host::Name(s.to_string()));
        }
        bail!("the policy server hostname does not follow the RFC 1123")
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Host::Name(s) => s.fmt(f),
            Host::Ipv4(ipv4_addr) => ipv4_addr.fmt(f),
            Host::Ipv6(ipv6_addr) => ipv6_addr.fmt(f),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PolicyServer {
    host: Host,
    #[serde(skip_serializing)]
    _port: Option<u16>,
}

impl fmt::Display for PolicyServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.host)
    }
}

impl FromStr for PolicyServer {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // No optional deprecated port for ipv6 parsing
        if let Ok(ipv6) = s.parse::<Ipv6Addr>() {
            return Ok(Self {
                host: Host::Ipv6(ipv6),
                _port: None,
            });
        }
        // If not an ipv6, split on `:` in case of optional port definition
        match s.split_once(':') {
            None => Ok(Self {
                host: s.parse()?,
                _port: None,
            }),
            Some((host, port)) => Ok(Self {
                host: host.parse()?,
                _port: Some(port.parse()?),
            }),
        }
    }
}
