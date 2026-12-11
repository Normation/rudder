// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use anyhow::bail;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, PartialOrd)]
pub struct NodeId(String);

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for NodeId {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let is_uuid = s.len() == 36
            && s.chars().enumerate().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => c == '-',
                _ => c.is_ascii_hexdigit(),
            });
        if s == "root" || is_uuid {
            Ok(Self(s.to_owned()))
        } else {
            bail!(
                "The node id format is incorrect. It should either be 'root' or a valid UUID. Found '{s}'"
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("root")]
    #[case(" root ")]
    #[case(" E745A140-40BC-4B86-B6DC-084488FC906B ")]
    #[case("e745a140-40bc-4b86-b6dc-084488fc906b")]
    fn parses_valid_ids(#[case] input: &str) {
        assert_eq!(input.parse::<NodeId>().unwrap().to_string(), input.trim());
    }

    #[rstest]
    #[case("rot")]
    #[case("{E745A140-40BC-4B86-B6DC-084488FC906B}")]
    #[case("e745a140_40bc_4b86_b6dc_084488fc906b")]
    fn rejects_invalid_ids(#[case] input: &str) {
        assert!(input.parse::<NodeId>().is_err());
    }
}
