// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS
use crate::{AgentState, Output, OutputArgs, agent_modified::canonify};
use anyhow::{Context, Result, bail};
use chrono::Local;
use clap::Args;
use parse_datetime::parse_datetime;
use regex::Regex;
use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Args, Debug)]
pub struct RestoreArgs {
    /// Restore the given backup
    #[arg(short = 'l', value_name = "BACKUP")]
    pub backup: Option<String>,

    /// Restore the nth backup, starting from the most recent
    #[arg(short = 'n', value_name = "N")]
    pub nth: Option<usize>,

    /// Restore the file as it was at a given date, in the date command format (see `man date`)
    #[arg(short = 'd', value_name = "DATE", allow_hyphen_values = true)]
    pub date: Option<String>,

    /// Force restore, do not ask for confirmation
    #[arg(short = 'f')]
    pub force: bool,

    /// Absolute path of the file to restore
    #[arg(value_name = "FILENAME")]
    pub file: PathBuf,

    #[command(flatten)]
    pub output: OutputArgs,
}

struct Backup {
    timestamp: i64,
    name: String,
}

pub fn run(state: &AgentState, options: &RestoreArgs) -> Result<ExitCode> {
    let out = Output::new(options.output);
    let file = &options.file;
    let dir = &state.paths.agent_modified_files;

    if !file.is_absolute() || !file.is_file() {
        bail!("You must provide a valid absolute file path argument");
    }
    let Some(name) = select_backup(dir, options)? else {
        bail!(
            "This file has not been modified recently or no backup has been found in {}",
            dir.display()
        );
    };
    let backup = dir.join(&name);
    if !backup.is_file() {
        bail!("Backup '{}' does not exist", backup.display());
    }
    let mut content =
        File::open(&backup).with_context(|| format!("Could not read '{}'", backup.display()))?;

    if !options.force && !confirm(file)? {
        return Ok(ExitCode::SUCCESS);
    }

    let current = dir.join(new_backup_name(file, &name));
    if current.exists() {
        bail!("Backup '{}' already exists", current.display());
    }
    fs::copy(file, &current)
        .with_context(|| format!("Could not back up '{}', not restoring it", file.display()))?;

    // Not fs::copy: it would also apply the permissions of the backup, which are usually 0600
    OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(file)
        .and_then(|mut target| io::copy(&mut content, &mut target))
        .with_context(|| {
            format!(
                "Could not restore '{}', its previous content is in '{}'",
                file.display(),
                current.display()
            )
        })?;
    out.ok(&format!("'{}' restored from '{name}'", file.display()));
    Ok(ExitCode::SUCCESS)
}

/// As in the shell version, `-l` has priority over `-n`, which has priority over `-d`
fn select_backup(dir: &Path, options: &RestoreArgs) -> Result<Option<String>> {
    if let Some(name) = &options.backup {
        if Path::new(name).file_name() != Some(OsStr::new(name)) {
            bail!("Invalid backup name '{name}', expected a file name");
        }
        return Ok(Some(name.clone()));
    }

    let mut backups = list_backups(dir, &options.file)?;
    let selected = if let Some(nth) = options.nth {
        // Falls back to the oldest backup when there are less than n
        backups.truncate(nth);
        backups.pop()
    } else if let Some(date) = &options.date {
        let date = parse_date(date)?;
        // A backup holds the content before a change, so the first one made after the date
        // has the content at that date. The shell version always took the most recent one.
        backups.into_iter().rfind(|b| b.timestamp >= date)
    } else {
        backups.into_iter().next()
    };
    Ok(selected.map(|b| b.name))
}

/// Backups of the file, most recent first
fn list_backups(dir: &Path, file: &Path) -> Result<Vec<Backup>> {
    // The date part prevents matching the backups of files sharing the same prefix.
    // CFEngine may add an extra '_' after the year, from the newline returned by ctime.
    let pattern = Regex::new(&format!(
        "^{}_([0-9]+)_[^_]*_[^_]*_.._.._.._.._...._+(cf_before_edit|cfsaved)$",
        canonify(file.as_os_str())
    ))?;

    let mut backups = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("Could not read '{}'", dir.display()))? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if let Some(captures) = pattern.captures(&name) {
            let timestamp = captures[1].parse()?;
            backups.push(Backup { timestamp, name });
        }
    }
    backups.sort_by(|a, b| (b.timestamp, &b.name).cmp(&(a.timestamp, &a.name)));
    Ok(backups)
}

/// Accepts the same formats as `date --date`, used by the shell version
fn parse_date(date: &str) -> Result<i64> {
    let date = parse_datetime(date).with_context(|| format!("Invalid date '{date}'"))?;
    Ok(date.unix_epoch_second())
}

fn new_backup_name(file: &Path, restored: &str) -> String {
    let suffix = if restored.ends_with("_cfsaved") {
        "cfsaved"
    } else {
        "cf_before_edit"
    };
    let date = Local::now().format("%s_%a_%b_%e_%H_%M_%S_%Y").to_string();
    format!(
        "{}_{}_{suffix}",
        canonify(file.as_os_str()),
        date.replace(' ', "_")
    )
}

fn confirm(file: &Path) -> Result<bool> {
    eprint!("overwrite '{}'? ", file.display());
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(answer.trim_start().to_lowercase().starts_with('y'))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::Paths;
    use rstest::rstest;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::{TempDir, tempdir};

    const OLDEST: &str = "1700000000_Tue_Nov_14_22_13_20_2023_cf_before_edit";
    const MIDDLE: &str = "1710000000_Sat_Mar__9_16_00_00_2024__cfsaved";
    const LATEST: &str = "1720000000_Wed_Jul__3_09_46_40_2024_cf_before_edit";

    /// A modified file, with three backups containing their own date
    fn fixture() -> (TempDir, AgentState, RestoreArgs) {
        let root = tempdir().unwrap();
        let file = root.path().join("é.conf");
        fs::write(&file, "current").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();

        let mut paths = Paths::unix();
        paths.agent_modified_files = root.path().join("modified-files");
        fs::create_dir(&paths.agent_modified_files).unwrap();
        for date in [OLDEST, MIDDLE, LATEST] {
            let backup = paths.agent_modified_files.join(name(&file, date));
            fs::write(&backup, date).unwrap();
            fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).unwrap();
        }

        let options = RestoreArgs {
            backup: None,
            nth: None,
            date: None,
            force: true,
            file,
            output: OutputArgs {
                quiet: true,
                no_color: true,
            },
        };
        (root, AgentState::new(paths), options)
    }

    fn name(file: &Path, date: &str) -> String {
        format!("{}_{date}", canonify(file.as_os_str()))
    }

    #[rstest]
    #[case::default(None, None, Some(LATEST))]
    #[case::first(Some(1), None, Some(LATEST))]
    #[case::second(Some(2), None, Some(MIDDLE))]
    #[case::more_than_available(Some(9), None, Some(OLDEST))]
    #[case::zero(Some(0), None, None)]
    #[case::date_before_all_backups(None, Some("@1690000000"), Some(OLDEST))]
    #[case::date_between_backups(None, Some("@1705000000"), Some(MIDDLE))]
    #[case::date_of_a_backup(None, Some("@1710000000"), Some(MIDDLE))]
    #[case::date_after_all_backups(None, Some("@1790000000"), None)]
    #[case::nth_over_date(Some(2), Some("@1790000000"), Some(MIDDLE))]
    fn selects_backup(
        #[case] nth: Option<usize>,
        #[case] date: Option<&str>,
        #[case] expected: Option<&str>,
    ) {
        let (_root, state, mut options) = fixture();
        options.nth = nth;
        options.date = date.map(String::from);
        assert_eq!(
            select_backup(&state.paths.agent_modified_files, &options).unwrap(),
            expected.map(|date| name(&options.file, date))
        );
    }

    #[rstest]
    #[case::utc("2024-03-09 16:00:00 UTC", 1710000000)]
    #[case::offset("2024-03-09T17:00:00+01:00", 1710000000)]
    #[case::month_name("9 Mar 2024 16:00 UTC", 1710000000)]
    #[case::relative("2024-03-08 16:00:00 UTC +1 day", 1710000000)]
    fn parses_date_command_formats(#[case] date: &str, #[case] expected: i64) {
        assert_eq!(parse_date(date).unwrap(), expected);
    }

    #[test]
    fn restores_content_and_can_be_undone() {
        let (_root, state, options) = fixture();
        assert_eq!(run(&state, &options).unwrap(), ExitCode::SUCCESS);
        assert_eq!(fs::read_to_string(&options.file).unwrap(), LATEST);
        let mode = fs::metadata(&options.file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644);

        let backups = list_backups(&state.paths.agent_modified_files, &options.file).unwrap();
        assert_eq!(backups.len(), 4);
        let undo = state.paths.agent_modified_files.join(&backups[0].name);
        assert_eq!(fs::read_to_string(undo).unwrap(), "current");
    }

    #[test]
    fn ignores_files_sharing_the_same_prefix() {
        let (_root, state, options) = fixture();
        let dir = &state.paths.agent_modified_files;
        let other = PathBuf::from(format!("{}.d/1", options.file.display()));
        fs::write(dir.join(name(&other, LATEST)), "other").unwrap();
        assert_eq!(list_backups(dir, &options.file).unwrap().len(), 3);
    }

    #[rstest]
    #[case::missing_backup(|o: &mut RestoreArgs| o.backup = Some("missing".to_string()))]
    #[case::outside_backup(|o: &mut RestoreArgs| o.backup = Some("../é.conf".to_string()))]
    #[case::invalid_date(|o: &mut RestoreArgs| o.date = Some("garbage".to_string()))]
    #[case::relative_file(|o: &mut RestoreArgs| o.file = PathBuf::from("Cargo.toml"))]
    fn errors_leave_everything_unchanged(#[case] change: fn(&mut RestoreArgs)) {
        let (root, state, mut options) = fixture();
        change(&mut options);
        assert!(run(&state, &options).is_err());
        let file = root.path().join("é.conf");
        assert_eq!(fs::read_to_string(&file).unwrap(), "current");
        let backups = list_backups(&state.paths.agent_modified_files, &file).unwrap();
        assert_eq!(backups.len(), 3);
    }
}
