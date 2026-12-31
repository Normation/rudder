// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2021 Normation SAS

//! Agent-side implementation of base module_type types

pub use rudder_commons::PolicyMode;
use std::process::exit;

use anyhow::{Error, Result};
use gumdrop::Options;
use serde::{Deserialize, Serialize};

use crate::parameters::Parameters;

pub mod cfengine;
pub mod file;
pub mod os_release;
pub mod parameters;
pub mod runner;
pub mod safefs;
#[cfg(feature = "splay")]
pub mod splay;

use crate::cfengine::protocol::Class;
pub use rudder_cli as cli;

/// Information about the module type to pass to the library.
///
/// These fields are the fields required by the library and need to be
/// implemented by all promise types.
#[derive(Debug, PartialEq, Eq, Serialize, Default, Clone)]
pub struct ModuleTypeMetadata {
    name: &'static str,
    features: Vec<&'static str>,
    agent_version: &'static str,
}

impl ModuleTypeMetadata {
    pub fn new(name: &'static str, features: Vec<&'static str>) -> Self {
        Self {
            name,
            features,
            agent_version: env!("CARGO_PKG_VERSION"),
        }
    }
}

/// Rudder module type
///
/// This is the interface to implement a generic Rudder module type.
///
/// This library provides adapters to connect it to our agents.
///
/// Protocol versioning will be handled by using different traits.
///
/// ## Metadata
///
/// Each promise type source must come with a metadata file in `YAML` format.
/// It contains the specifications of the module type inputs and outputs,
/// along with documentation.
///
/// The metadata will be included at compile time to allow distributing a unique file.
///
/// ## Run model
///
/// The module type for will be started and initialized only once for each agent run.
/// Following requests will be handled sequentially.
///
/// Implementation *must* allow concurrent run of the module type (or prevent it totally).
///
/// ## Documentation
///
/// The module is able to generate documentation from the given metadata.
pub trait ModuleType0 {
    /// Load metadata from default `rudder_module_type.yml` and `README.md` files
    fn metadata(&self) -> ModuleTypeMetadata;

    /// Executed before any promise
    ///
    /// Can be used for set-up tasks (connecting to a server, spawning a daemon, etc.)
    fn init(&mut self) -> ProtocolResult {
        ProtocolResult::Success
    }

    /// Checks parameter validity
    ///
    /// Should be used for advanced parameter's validation, additionally to
    /// validation of parameters types.
    fn validate(&self, _parameters: &Parameters) -> ValidateResult {
        Ok(())
    }

    /// Test if the policy is applied and make changes if needed
    ///
    /// Assumes validation has already been done.
    ///
    /// Does not need to be implemented for promises that should be evaluated every time
    /// (usually actions).
    ///
    /// ## Design
    ///
    /// We use a single `checkApply` method instead of separate check and apply to allow simpler
    /// implementing, especially as the two are often very similar.
    ///
    /// ## Parameters
    ///
    /// We pass a generic `serde_json::Value`. This allows the module type to chose how to treat it,
    /// either parse it completely into structs or leave some generic parts (arbitrary key value, etc.).
    fn check_apply(&mut self, mode: PolicyMode, parameters: &Parameters) -> CheckApplyResult;

    /// Run before normal executor termination,
    ///
    /// can be used for clean up tasks.
    fn terminate(&mut self) -> ProtocolResult {
        ProtocolResult::Success
    }
}

pub type ValidateResult = Result<()>;

/// We don't map detailed Rudder types here (`compliance_` vs. `result_`, _na, etc.) for two reasons:
///
/// * We want to abstract external concerns as much as possible and make the interface minimal.
///   It is up to the calling agent to map the outcome to the expected semantic.
/// * To match CFEngine's behavior
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum Outcome {
    Success(Option<String>),
    Repaired(String, Vec<Class>),
}

impl Outcome {
    pub fn repaired<S: Into<String>>(message: S) -> Self {
        Self::Repaired(message.into(), vec![])
    }
    pub fn repaired_with<S: Into<String>>(message: S, classes: Vec<Class>) -> Self {
        Self::Repaired(message.into(), classes)
    }

    pub fn success() -> Self {
        Self::Success(None)
    }

    pub fn success_with<S: Into<String>>(message: S) -> Self {
        Self::Success(Some(message.into()))
    }
}

/// Promise application result
pub type CheckApplyResult = Result<Outcome>;

/// Init/Terminate result
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, Clone)]
pub enum ProtocolResult {
    /// Success
    Success,
    /// Error
    ///
    /// Parameter will be logged at error level
    Failure(String),
    /// Unexpected error
    ///
    /// Parameter will be logged at error level
    Error(String),
}

/// Represents a connector able to run the given module_type implementation.
///
/// Version 0 is for CFEngine custom promise types.
pub trait Runner0 {
    fn run<T: ModuleType0>(&self, module_type: T) -> Result<(), Error>;
}

/// Automatically select the right runner for the target platform and run it with
/// default settings.
pub fn run_module<T: ModuleType0>(module_type: T) -> Result<(), Error> {
    let cli_cfg = CliConfiguration::parse_args_default_or_exit();

    if cli_cfg.version {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        exit(0)
    } else if cli_cfg.info {
        let metadata = module_type.metadata();
        println!("{}", serde_json::to_string(&metadata)?);
        exit(0)
    }

    use crate::cfengine::CfengineRunner;
    CfengineRunner::new().run(module_type)?;
    Ok(())
}

#[derive(Debug, Options)]
// version and description are taken from Cargo.toml
pub struct CliConfiguration {
    #[options(help = "print JSON information about the module type")]
    pub info: bool,
    /// Automatically used by the help flag
    #[options(help = "print help message")]
    help: bool,
    #[options(help = "print version", short = "V")]
    pub version: bool,
    #[options(help = "verbose", short = "v")]
    pub verbose: bool,
    #[options(help = "noop option")]
    pub cfengine: bool,
}

/// Provide facts about the system
///
/// Some of these are also provided by the agent, but we need to be able to run in standalone mode.
pub mod inventory {
    use anyhow::{Result, bail};
    use rudder_commons::NODE_ID_PATH;
    use std::fs;
    use std::path::Path;

    /// Only works on a system managed by a Rudder agent
    ///
    /// Should not be used for development or testing purposes.
    pub fn system_node_id() -> Result<String> {
        Ok(if Path::new(NODE_ID_PATH).exists() {
            fs::read_to_string(NODE_ID_PATH)?
        } else {
            bail!("Could not find node id file {}", NODE_ID_PATH)
        })
    }
}

#[cfg(target_family = "unix")]
pub fn ensure_root_user() -> Result<()> {
    use anyhow::bail;
    use std::os::unix::fs::MetadataExt;

    let uid = std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(0);
    if uid != 0 {
        bail!("This program needs to run as root, aborting.");
    }
    Ok(())
}

#[cfg(feature = "backup")]
pub mod backup {
    //! Helper to produce Rudder-compatible backup files
    //!
    //! The output filename format is taken from our Unix agent.
    //!
    //! Dates are all localtime.

    use chrono::Locale;
    use chrono::prelude::*;
    use rudder_commons::canonify;
    use std::{
        fmt,
        path::{Path, PathBuf},
    };

    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    pub enum Backup {
        BeforeEdit,
        Moved,
    }

    impl fmt::Display for Backup {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(
                f,
                "{}",
                match self {
                    // TODO remove _cf_ prefix?
                    Self::BeforeEdit => "cf_before_edit",
                    Self::Moved => "cf_moved",
                }
            )
        }
    }

    impl Backup {
        pub fn backup_file(self, source: &Path) -> PathBuf {
            let now: DateTime<Utc> = Utc::now();
            self.backup_file_timestamp(source, now.timestamp())
        }

        pub fn backup_file_timestamp(self, source: &Path, timestamp: i64) -> PathBuf {
            let now: DateTime<Utc> = Utc.timestamp_opt(timestamp, 0).unwrap();
            let file = format!(
                "{}_{}_{}_{}",
                source.to_string_lossy(),
                now.timestamp(),
                //now.to_rfc3339(),
                // ctime as used by CFEngine, but it is locale-dependant
                now.format_localized("%c", Locale::POSIX),
                self
            );
            PathBuf::from(canonify(&file))
        }
    }

    #[cfg(test)]
    mod tests {
        use pretty_assertions::assert_eq;

        use super::*;

        #[test]
        fn it_generates_backup_file_names() {
            let backup = Backup::BeforeEdit
                .backup_file_timestamp(Path::new("/opt/rudder/etc/relayd/main.conf"), 1653943305);
            // CFEngine format
            assert_eq!(
                backup.to_string_lossy(),
                "_opt_rudder_etc_relayd_main_conf_1653943305_Mon_May_30_20_41_45_2022_cf_before_edit"
            );
            // RFC3339 format
            //assert_eq!(backup.to_string_lossy(), "_opt_rudder_etc_relayd_main_conf_1653943305_2022_05_30T20_41_45_00_00_cf_before_edit");
        }
    }
}

#[cfg(feature = "diff")]
pub mod diff {
    use similar::{Algorithm, udiff::unified_diff};

    /// Compute the unified diff string between two strings.
    ///
    /// Uses three lines of context.
    pub fn diff(a: &str, b: &str) -> String {
        let diff_1 = unified_diff(Algorithm::Myers, a, b, 1, None);

        // Give more context if the diff is short enough.
        if diff_1.len() > 100 {
            diff_1
        } else {
            unified_diff(Algorithm::Myers, a, b, 3, None)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn test_diff() {
            let a = "foo\nbar\nbaz\n";
            let b = "foo\nbaz\nbar\n";
            let diff = diff(a, b);
            assert_eq!(diff, "@@ -1,3 +1,3 @@\n foo\n+baz\n bar\n-baz\n");
        }
    }
}

pub mod encoding {
    use anyhow::{Context, Result, bail};
    use skip_bom::{BomType, BomsBytesTest};
    use std::borrow::Cow;
    use std::path::Path;

    use crate::atomic_file_write;

    /// Read a Unicode file to a string.
    /// Accept UTF8 with BOM, UTF8 without BOM, UTF16LE with BOM
    // Other formats could be added easily.
    pub fn unicode_file_to_string<P: AsRef<Path>>(path: P) -> Result<String> {
        let name = path.as_ref().to_string_lossy();
        let content =
            std::fs::read(&path).with_context(|| format!("File '{name}' could not be read"))?;
        Ok(decode_unicode(&content, &name)?.into_owned())
    }

    /// Same as [`unicode_file_to_string`], for content which is already in memory.
    ///
    /// UTF8 content is not copied. `name` is only used in error messages.
    pub fn decode_unicode<'a>(content: &'a [u8], name: &str) -> Result<Cow<'a, str>> {
        let (bom, content) = match BomType::try_find_bytes_bom(content, BomType::all()) {
            BomsBytesTest::Complete {
                bom_type,
                additional_bytes,
            } => (bom_type, additional_bytes),
            // The content is shorter than any BOM it could start with (an empty file in particular).
            // Treat it as plain UTF-8.
            BomsBytesTest::Incomplete => (None, content),
        };

        match bom {
            Some(BomType::UTF16LE) => match content.as_chunks::<2>() {
                (chunks, []) => char::decode_utf16(chunks.iter().copied().map(u16::from_le_bytes))
                    .collect::<Result<_, _>>()
                    .map(Cow::Owned)
                    .with_context(|| format!("Invalid UTF16 file '{name}'")),
                _ => bail!("Invalid UTF16 file '{name}': missing byte"),
            },
            Some(BomType::UTF8) | None => str::from_utf8(content)
                .map(Cow::Borrowed)
                .with_context(|| format!("Invalid UTF8 file '{name}'")),
            Some(bom) => {
                bail!("Could not decode file '{name}': unsupported encoding '{bom:?}'")
            }
        }
    }

    pub enum Encoding {
        UTF8,
        UTF16LE,
    }

    fn encode_unicode_data(data: &str, encoding: Encoding) -> Vec<u8> {
        match encoding {
            #[cfg(target_family = "unix")]
            Encoding::UTF8 => data.as_bytes().to_vec(),
            #[cfg(target_family = "windows")]
            Encoding::UTF8 => {
                // PowerShell requires a BOM when dealing with UTF-8.
                let utf8_bom = &[0xEF, 0xBB, 0xBF];
                [utf8_bom, data.as_bytes()].concat()
            }
            Encoding::UTF16LE => {
                let utf16_data: Vec<u8> =
                    data.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();

                let utf16_le_bom = &[0xFF, 0xFE];
                [utf16_le_bom, utf16_data.as_slice()].concat()
            }
        }
    }

    /// Encode and atomically write a string to a file.
    /// Supported encodings are UTF-8 and UTF-16LE, on Windows a BOM is prepended to the UTF-8
    /// encoded data.
    pub fn write_file(data: &str, path: &Path, encoding: Encoding) -> Result<()> {
        let encoded_data = encode_unicode_data(data, encoding);
        atomic_file_write::atomic_write(path, &encoded_data)?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn test_unicode_file_to_string() {
            let test_value = "# éoùçà\n".to_string();
            let res = unicode_file_to_string("src/test/utf8-nobom.txt");
            assert!(res.is_ok(), "Test utf8-nobom ok");
            assert_eq!(res.unwrap(), test_value, "Test utf8-nobom value");
            let res = unicode_file_to_string("src/test/utf8-bom.txt");
            assert!(res.is_ok(), "Test utf8-bom ok");
            assert_eq!(res.unwrap(), test_value, "Test utf8-bom value");
            let res = unicode_file_to_string("src/test/utf16-bom.txt");
            assert!(res.is_ok(), "Test utf16-bom ok");
            assert_eq!(res.unwrap(), test_value, "Test utf16-bom value");
            let res = unicode_file_to_string("src/test/utf16-nobom.txt");
            assert!(res.is_err(), "Test utf16-nobom err");
        }

        #[test]
        fn test_unicode_file_to_string_short_files() {
            // Too short for a BOM to be detected, but still valid UTF-8. `+` is also the start of the
            // UTF-7 BOM.
            let dir = tempfile::tempdir().unwrap();
            for content in ["", "a", "+"] {
                let path = dir.path().join("short.txt");
                std::fs::write(&path, content).unwrap();
                assert_eq!(unicode_file_to_string(&path).unwrap(), content);
            }
        }

        #[test]
        fn test_encode_data_to_utf16_bom() {
            let data = encode_unicode_data("# éoùçà\n", Encoding::UTF16LE);
            let utf_16_with_bom = std::fs::read("src/test/utf16-bom.txt").unwrap();
            assert_eq!(utf_16_with_bom, data);
        }

        #[test]
        #[cfg(target_family = "unix")]
        fn test_encode_data_to_utf8() {
            let data = encode_unicode_data("# éoùçà\n", Encoding::UTF8);
            let utf8_with_no_bom = std::fs::read("src/test/utf8-nobom.txt").unwrap();
            assert_eq!(utf8_with_no_bom, data);
        }

        #[test]
        #[cfg(target_family = "windows")]
        fn test_encode_data_to_utf8() {
            let data = encode_unicode_data("# éoùçà\n", Encoding::UTF8);
            let utf8_with_bom = std::fs::read("src/test/utf8-bom.txt").unwrap();
            assert_eq!(utf8_with_bom, data);
        }
    }
}

/// We could use <https://crates.io/crates/atomic-write-file> for more advanced use-cases
/// (larger files, std-like interface, etc.), but this is enough for our current needs.
pub mod atomic_file_write {
    use anyhow::Result;
    use std::io::Write;
    use std::path::Path;

    /// Replace the content of `dst`, or create it. Readers see either the old or the new content.
    ///
    /// The result is always a new file, with the permissions of any new file: nothing is copied from
    /// the replaced file, as it can have been created by another user.
    ///
    /// On Linux, the path of the directory is resolved by `safefs`, with
    /// `TrustPolicy::CfengineCompatible`. In particular, paths going through untrusted symlinks are
    /// refused.
    pub fn atomic_write(dst: &Path, content: &[u8]) -> Result<()> {
        // Same mode as `File::create`, restricted by the umask
        replace(dst, content, 0o666, true)
    }

    /// Same as [`atomic_write`], for content that other users must not read, like reports and backups.
    ///
    /// On Unix, only the owner can access the file. As it is a new file, a user who has already opened
    /// the previous one cannot read the new content.
    ///
    /// It is not flushed to disk, as reports are written at each run: the content can be lost if the
    /// system crashes.
    pub fn write_private(dst: &Path, content: &[u8]) -> Result<()> {
        replace(dst, content, 0o600, false)
    }

    #[cfg(target_os = "linux")]
    fn replace(dst: &Path, content: &[u8], mode: u32, sync: bool) -> Result<()> {
        use crate::safefs::{SafeDir, TrustPolicy};
        use uuid::Uuid;

        // The destination can legitimately be in a directory owned by any user
        let (dir, name) = SafeDir::open_parent(dst, TrustPolicy::CfengineCompatible)?;
        // Not `tempfile`, as it works with paths: it would resolve the directory again to create, rename
        // and remove the file, and follow a symlink which has replaced it since it was checked.
        //
        // The name is unpredictable, so that users who can write to the directory cannot block the
        // creation by using it first.
        let tmp_name = format!(".{}.rudder_tmp", Uuid::new_v4());

        let mut tmp_file = dir.create_new(&tmp_name, mode)?;
        let result = tmp_file
            .write_all(content)
            .and_then(|()| if sync { tmp_file.sync_all() } else { Ok(()) })
            .map_err(anyhow::Error::from)
            .and_then(|()| Ok(dir.rename(&tmp_file, &tmp_name, name)?));
        if result.is_err() {
            // The first error is the interesting one
            let _ = dir.remove_file(&tmp_name);
        }
        result?;

        if sync {
            // Ensure the directory entry is flushed to disk
            dir.sync()?;
        }
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    #[cfg_attr(not(unix), allow(unused_variables))]
    fn replace(dst: &Path, content: &[u8], mode: u32, sync: bool) -> Result<()> {
        let mut builder = tempfile::Builder::new();
        builder.suffix(".rudder_tmp");
        #[cfg(unix)]
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(mode));

        let mut tmp_file = builder.tempfile_in(dst.parent().unwrap_or(Path::new(".")))?;
        tmp_file.write_all(content)?;
        if sync {
            tmp_file.as_file().sync_all()?;
        }
        tmp_file.persist(dst)?;

        // Ensure the directory entry is flushed to disk.
        // Windows does not allow opening a directory as a file, and `MoveFileEx` is
        // already durable there, so this is Unix-only.
        #[cfg(unix)]
        if sync && let Some(parent) = dst.parent() {
            std::fs::File::open(parent)?.sync_all()?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::fs;

        #[test]
        fn test_diff() {
            let temp_dir = tempfile::tempdir().unwrap();
            let file_path = temp_dir.path().join("test_file.txt");
            let content = b"Hello, world!";
            atomic_write(&file_path, content).unwrap();
            let read_content = fs::read(&file_path).unwrap();
            assert_eq!(read_content, content);
        }

        #[test]
        fn it_does_not_reuse_a_planted_temporary_file() {
            let dir = tempfile::tempdir().unwrap();
            let planted = dir.path().join("conf.rudder_tmp");
            fs::write(&planted, "planted").unwrap();

            atomic_write(&dir.path().join("conf.ini"), b"content").unwrap();

            assert_eq!(fs::read(&planted).unwrap(), b"planted");
        }

        #[cfg(unix)]
        #[test]
        fn it_does_not_write_through_a_planted_symlink() {
            let dir = tempfile::tempdir().unwrap();
            let victim = dir.path().join("victim");
            fs::write(&victim, "precious").unwrap();
            std::os::unix::fs::symlink(&victim, dir.path().join("conf.rudder_tmp")).unwrap();
            let dst = dir.path().join("conf.ini");

            atomic_write(&dst, b"content").unwrap();

            assert_eq!(fs::read(&victim).unwrap(), b"precious");
            assert!(fs::symlink_metadata(&dst).unwrap().is_file());
            assert_eq!(fs::read(&dst).unwrap(), b"content");
        }

        #[cfg(unix)]
        #[test]
        fn replacement_uses_file_creation_permissions() {
            use std::{fs::Permissions, os::unix::fs::PermissionsExt};
            let dir = tempfile::tempdir().unwrap();
            let reference = dir.path().join("reference");
            let expected = fs::File::create(reference)
                .unwrap()
                .metadata()
                .unwrap()
                .permissions();
            let dst = dir.path().join("conf.ini");
            fs::write(&dst, "old").unwrap();
            fs::set_permissions(&dst, Permissions::from_mode(0o700)).unwrap();

            atomic_write(&dst, b"content").unwrap();

            assert_eq!(fs::metadata(dst).unwrap().permissions(), expected);
        }

        #[cfg(unix)]
        #[test]
        fn private_content_is_only_accessible_to_the_owner() {
            use std::{fs::Permissions, io::Read, os::unix::fs::PermissionsExt};

            let dir = tempfile::tempdir().unwrap();
            let existing = dir.path().join("existing");
            fs::write(&existing, "old").unwrap();
            fs::set_permissions(&existing, Permissions::from_mode(0o644)).unwrap();
            // Another user can have opened it before
            let mut reader = fs::File::open(&existing).unwrap();

            for path in [existing, dir.path().join("new")] {
                write_private(&path, b"private").unwrap();
                assert_eq!(fs::read(&path).unwrap(), b"private");
                let mode = fs::metadata(&path).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o600, "{}", path.display());
            }

            let mut seen = String::new();
            reader.read_to_string(&mut seen).unwrap();
            assert_eq!(seen, "old");
        }

        #[test]
        fn it_removes_the_temporary_file_on_failure() {
            let dir = tempfile::tempdir().unwrap();
            // A file cannot replace a directory
            let dst = dir.path().join("conf");
            fs::create_dir(&dst).unwrap();

            atomic_write(&dst, b"content").unwrap_err();

            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }

        #[test]
        fn it_accepts_parent_dir_components() {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("sub")).unwrap();

            atomic_write(&dir.path().join("sub/../conf.ini"), b"content").unwrap();

            assert_eq!(fs::read(dir.path().join("conf.ini")).unwrap(), b"content");
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn it_resolves_the_directory_with_safefs() {
            use crate::safefs::SafeFsError;

            // Testing with untrusted symlinks requires another user, but the kernel would also
            // follow this one
            let dir = tempfile::tempdir().unwrap();
            let dst = Path::new("/proc/self/root")
                .join(dir.path().strip_prefix("/").unwrap())
                .join("conf.ini");

            let err = atomic_write(&dst, b"content").unwrap_err();

            assert!(matches!(
                err.downcast_ref(),
                Some(SafeFsError::ProcfsSymlink(_))
            ));
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        }
    }
}
