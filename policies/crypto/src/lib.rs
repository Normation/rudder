// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Keys and certificates of the agent: reading, creating, and repairing them. See
//! DESIGN.md.
//!
//! [`identity::ensure`] is the entry point to get a node's files right.

pub mod certificate;
mod file;
pub mod identity;
pub mod key;
