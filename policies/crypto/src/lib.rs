// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

//! Cryptographic primitives shared by the agent and the relay, on a pluggable
//! [`backend`]: OpenSSL or pure Rust.

pub mod agent;
pub mod backend;
pub mod certificate;
pub mod cms;
mod file;
pub mod key;
mod pem;
mod smime;

/// Runs generic test functions (`fn name<B: Backend>()`) once per enabled backend, as
/// `<module>::openssl_backend::name` and `<module>::rustcrypto_backend::name`. Attributes before a
/// name, such as `#[cfg(unix)]`, apply to its tests.
#[cfg(test)]
macro_rules! backend_tests {
    ($($(#[$attr:meta])* $test:ident),+ $(,)?) => {
        #[cfg(feature = "openssl")]
        mod openssl_backend {
            $( $(#[$attr])* #[test] fn $test() { super::$test::<crate::backend::OpenSsl>() } )+
        }
        #[cfg(feature = "rustcrypto")]
        mod rustcrypto_backend {
            $( $(#[$attr])* #[test] fn $test() { super::$test::<crate::backend::RustCrypto>() } )+
        }
    };
}
#[cfg(test)]
pub(crate) use backend_tests;
