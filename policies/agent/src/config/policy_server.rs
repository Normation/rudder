// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, PartialOrd, Eq)]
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

/// Parse the policy server file, ignoring optional port as it
/// is only used to configure the cfengine port
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PolicyServer {
    pub host: Host,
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

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case::short_name("server", Host::Name("server".to_owned()))]
    #[case::fqdn("server.rudder.local", Host::Name("server.rudder.local".to_owned()))]
    #[case::ipv4("1.2.3.4", Host::Ipv4("1.2.3.4".parse::<Ipv4Addr>().unwrap()))]
    #[case::ipv6("2001:db8::1", Host::Ipv6("2001:db8::1".parse::<Ipv6Addr>().unwrap()))]
    #[case::ipv6_full("2001:0db8:0000:0000:0000:0000:0000:0001", Host::Ipv6("2001:db8::1".parse::<Ipv6Addr>().unwrap()))]
    #[case::invalid_ip_as_hostname("1.2.3.257", Host::Name("1.2.3.257".to_owned()))]
    fn parses_valid_host(#[case] input: &str, #[case] expected: Host) {
        assert_eq!(input.parse::<Host>().unwrap(), expected);
    }

    #[rstest]
    #[case::empty("")]
    #[case::space("rudder server")]
    #[case::underscore("rudder_server")]
    #[case::bracket_ipv6("[2001:db8::1]")]
    fn rejects_invalid_host(#[case] input: &str) {
        assert!(input.parse::<Host>().is_err());
    }

    #[rstest]
    #[case::name("rudder.example.com", Host::Name("rudder.example.com".to_owned()), None)]
    #[case::name_andport("rudder.example.com:443", Host::Name("rudder.example.com".to_owned()), Some(443))]
    #[case::ipv4("1.2.3.4", Host::Ipv4("1.2.3.4".parse::<Ipv4Addr>().unwrap()), None)]
    #[case::ipv4_andport("1.2.3.4:5309", Host::Ipv4("1.2.3.4".parse::<Ipv4Addr>().unwrap()), Some(5309))]
    #[case::ipv6("2001:db8::1", Host::Ipv6("2001:db8::1".parse::<Ipv6Addr>().unwrap()), None)]
    #[case::ipv6_full("2001:0db8:0000:0000:0000:0000:0000:5309", Host::Ipv6("2001:db8::5309".parse::<Ipv6Addr>().unwrap()), None)]
    #[case::ipv6_andporto_as_ipv6("2001:db8::1:5309", Host::Ipv6("2001:db8::1:5309".parse::<Ipv6Addr>().unwrap()), None)]
    fn parses_valid_policy_server(
        #[case] input: &str,
        #[case] host: Host,
        #[case] port: Option<u16>,
    ) {
        let server: PolicyServer = input.parse().unwrap();
        assert_eq!(server.host, host);
        assert_eq!(server._port, port);
    }

    #[rstest]
    #[case::empty("")]
    #[case::space("rudder server")]
    #[case::underscore("rudder_server")]
    #[case::bracket_ipv6("[2001:db8::1]")]
    fn rejects_invalid_policy_server(#[case] input: &str) {
        assert!(input.parse::<PolicyServer>().is_err());
    }
}
