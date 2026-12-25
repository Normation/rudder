// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2023 Normation SAS

use std::{
    collections::HashMap,
    collections::hash_map::Entry,
    fs::{self, *},
    io::{BufRead, BufWriter, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail};
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

use super::archive::Rpkg;
use crate::{
    archive::{PackageScript, PackageScriptArg, PlannedPackage},
    plugin::SafePackageName,
    plugin::{self, short_name},
    repo_index::RepoIndex,
    webapp::Webapp,
};

// Packages holds the resolved dependencies
// Errors holds the resolution that failed
pub struct DependencyResolutionResult {
    pub packages: Vec<PlannedPackage>,
    pub errors: Vec<anyhow::Error>,
}

#[derive(PartialEq)]
pub enum UninstallMode {
    Full,
    Upgrade,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub struct Database {
    #[serde(skip)]
    path: PathBuf,
    pub plugins: HashMap<String, InstalledPlugin>,
}

impl Database {
    #[cfg(test)]
    pub fn new(path: PathBuf, plugins: HashMap<String, InstalledPlugin>) -> Self {
        Self { path, plugins }
    }

    pub fn read(path: &Path) -> Result<Database> {
        Ok(if path.exists() {
            let data = std::fs::read_to_string(path).with_context(|| {
                format!(
                    "Failed to read the installed plugin database in {}",
                    path.display()
                )
            })?;
            let mut db: Database = serde_json::from_str(&data)?;
            db.path = path.to_path_buf();
            db
        } else {
            debug!("No database yet, using an empty one");
            Self {
                path: path.to_path_buf(),
                plugins: HashMap::new(),
            }
        })
    }

    pub fn insert(&mut self, k: String, v: InstalledPlugin) -> Result<()> {
        self.plugins.insert(k, v);
        self.write()
    }

    pub fn write(&mut self) -> Result<()> {
        debug!(
            "Updating the installed plugin database in '{}'",
            self.path.display()
        );
        create_dir_all(self.path.parent().unwrap())?;
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&self.path)?;
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, &self).with_context(|| {
            format!(
                "Failed to update the installed plugins database {}",
                self.path.display()
            )
        })?;
        Ok(())
    }

    /// Return the plugin containing a given jar
    pub fn plugin_provides_jar(&self, jar: &String) -> Option<&InstalledPlugin> {
        self.plugins
            .values()
            .find(|p| p.metadata.jar_files.contains(jar))
    }

    /// Parse the targets given on the command line, then resolve their dependencies.
    /// A package failing to resolve will not stop the whole resolution, it will add an entry
    /// in the DependencyResolutionResult
    pub fn resolve_cli_targets(
        &self,
        args: &[String],
        force: bool,
        index: Option<&RepoIndex>,
        webapp: &Webapp,
    ) -> DependencyResolutionResult {
        let mut errors = Vec::new();
        let targets = args
            .iter()
            .filter_map(|arg| {
                PlannedPackage::from_cli_arg(arg, force, index, webapp)
                    .map_err(|e| errors.push(e.context(format!("Could not resolve '{arg}'"))))
                    .ok()
            })
            .collect();
        let mut resolution = self.resolve_plugins_to_install(targets, force, index, webapp);
        errors.append(&mut resolution.errors);
        resolution.errors = errors;
        resolution
    }

    fn resolve_plugins_to_install(
        &self,
        targets: Vec<PlannedPackage>,
        force: bool,
        index: Option<&RepoIndex>,
        webapp: &Webapp,
    ) -> DependencyResolutionResult {
        let mut errors = Vec::new();
        let mut order: Vec<SafePackageName> = Vec::new();
        let mut packages_to_install: HashMap<SafePackageName, PlannedPackage> = HashMap::new();
        // Local packages win over the index, as explicit targets and as dependencies
        let locals: HashMap<SafePackageName, PlannedPackage> = targets
            .iter()
            .filter(|p| matches!(p, PlannedPackage::Local(_)))
            .map(|p| (p.get_metadata().name.clone(), p.clone()))
            .collect();
        let targets = targets
            .into_iter()
            .map(|p| locals.get(&p.get_metadata().name).cloned().unwrap_or(p));

        // Resolve the dependencies
        for pp in targets {
            let packages = match (
                force,
                pp.get_plugin_dependencies(&self.plugins, &locals, index, webapp),
            ) {
                (_, Ok(d)) => d,
                (true, Err(e)) => {
                    warn!(
                        "Could not resolve the dependencies of {}, still continuing the install as --force was given: {e:?}",
                        pp.get_metadata().name
                    );
                    vec![]
                }
                (false, Err(e)) => {
                    errors.push(e.context(format!(
                        "Could not resolve the dependencies of {}",
                        pp.get_metadata().name
                    )));
                    continue;
                }
            };
            // get_plugin_dependencies returns an ordered dependency list, already resolved.
            // insert the resolved dependency if not yet seen
            for p in packages {
                let packages_name = p.get_metadata().name.clone();
                match packages_to_install.entry(packages_name.clone()) {
                    Entry::Vacant(e) => {
                        order.push(packages_name.clone());
                        e.insert(p);
                    }
                    Entry::Occupied(_) => (),
                }
            }
            // insert the target if not yet seen
            let name = pp.get_metadata().name.clone();
            if let Entry::Vacant(e) = packages_to_install.entry(name.clone()) {
                order.push(name);
                e.insert(pp);
            }
        }
        DependencyResolutionResult {
            packages: order
                .into_iter()
                .filter_map(|x| packages_to_install.remove(&x))
                .collect(),
            errors,
        }
    }

    pub fn install(&mut self, force: bool, candidate: &Rpkg, webapp: &mut Webapp) -> Result<()> {
        info!("Installing {}", candidate.metadata.name);
        if self
            .plugins
            .contains_key(&candidate.metadata.name.to_string())
        {
            info!(
                "Plugin {} already installed, upgrading",
                candidate.metadata.short_name()
            );
        }
        candidate.install(force, self, webapp)?;
        Ok(())
    }

    pub fn uninstall(
        &mut self,
        plugin_name: &str,
        mode: UninstallMode,
        webapp: &mut Webapp,
    ) -> Result<()> {
        let short_name = short_name(plugin_name);
        // Pre and Postrm scripts are not run when uninstalling for an upgrade
        let full_uninstall = mode == UninstallMode::Full;
        // Return Ok if not installed
        if !self.plugins.contains_key(plugin_name) {
            info!("Plugin {} is not installed.", short_name);
            return Ok(());
        }
        // Disable the jar files if any
        let installed_plugin = self.plugins.get(plugin_name).ok_or(anyhow!(
            "Could not extract data for plugin {} in the database",
            short_name
        ))?;
        debug!(
            "Uninstalling plugin {} (version {})",
            short_name, installed_plugin.metadata.version
        );
        installed_plugin.disable(webapp)?;
        if full_uninstall {
            installed_plugin
                .metadata
                .run_package_script(PackageScript::Prerm, PackageScriptArg::None)?;
        }
        match installed_plugin.remove_installed_files() {
            Ok(()) => (),
            Err(e) => debug!("{}", e),
        }
        if full_uninstall {
            installed_plugin
                .metadata
                .run_package_script(PackageScript::Postrm, PackageScriptArg::None)?;
        }
        // Remove associated package scripts and plugin folder
        let mut dirs = vec![installed_plugin.metadata.scripts_dir()];
        if full_uninstall {
            dirs.push(installed_plugin.metadata.content_dir())
        }
        for dir in dirs {
            debug!("Removing the package folder '{}'", dir.display());
            if dir.exists()
                && let Err(e) = fs::remove_dir_all(&dir)
            {
                warn!(
                    "Could not remove the package folder '{}'.\n{:?}",
                    dir.display(),
                    e
                )
            }
        }
        // Update the database
        self.plugins.remove(plugin_name);
        self.write()?;
        info!("Plugin {} successfully uninstalled", short_name);
        Ok(())
    }

    /// Write the statuses of the plugins that are not enabled, one per line, for
    /// [`Self::enabled_plugins_restore`] to read back.
    ///
    /// Where the snapshot is kept is the caller's business: we write to a stream it gives us,
    /// usually our own stdout with the packaging redirecting it into a root-owned file. Opening
    /// that file ourselves would mean handling, as root, a path in a directory we do not control.
    pub fn disabled_plugins_save(&self, out: &mut impl Write, webapp: &mut Webapp) -> Result<()> {
        const FAILED: &str = "Failed to write the plugins statuses";
        let enabled_jars = webapp.jars()?;
        for (name, p) in self.plugins.iter().sorted_by_key(|x| x.0) {
            if !p.metadata.jar_files.is_empty()
                && !p
                    .metadata
                    .jar_files
                    .iter()
                    .all(|j| enabled_jars.contains(j))
            {
                writeln!(out, "disabled {name}").context(FAILED)?;
            }
        }
        out.flush().context(FAILED)
    }

    fn apply_plugin_status_line_from_backup(&self, line: &str, webapp: &mut Webapp) -> Result<()> {
        let mut split = line.split_whitespace();
        let status = split.next().with_context(|| {
            format!("Failed to parse the plugin status from the status backup file line '{line}'")
        })?;
        let plugin_name = split.next().with_context(|| {
            format!("Failed to parse the plugin name from the status backup file line '{line}'")
        })?;
        if plugin_name.ends_with(".jar") && plugin_name.starts_with('/') {
            match status {
                "disabled" => webapp.disable_jars(&[plugin_name.to_owned()]),
                "enabled" => webapp.enable_jars(&[plugin_name.to_owned()]),
                _ => bail!("Unexpected plugin status in the backup file: {}", line),
            }
        } else {
            let i = self.plugins.get(plugin_name).context(format!(
                "The plugin {plugin_name} is not installed, it could not be enabled."
            ))?;
            match status {
                "disabled" => i.disable(webapp),
                "enabled" => i.enable(webapp),
                _ => bail!("Unexpected plugin status in the backup file: {}", line),
            }
        }
    }

    /// Restore the plugin statuses read from `input`, usually our own stdin with the packaging
    /// redirecting the snapshot into it. Empty input restores nothing.
    pub fn enabled_plugins_restore(&self, input: impl BufRead, webapp: &mut Webapp) -> Result<()> {
        for line in input.lines() {
            let line = line.context("Failed to read the plugins statuses")?;
            if let Err(e) = self.apply_plugin_status_line_from_backup(&line, webapp) {
                warn!("{:?}", e)
            }
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone)]
pub struct InstalledPlugin {
    pub files: Vec<String>,

    #[serde(flatten)]
    pub metadata: plugin::Metadata,
}

impl InstalledPlugin {
    pub fn disable(&self, webapp: &mut Webapp) -> Result<()> {
        info!("Disabling plugin {}", self.metadata.short_name());
        if self.metadata.jar_files.is_empty() {
            debug!(
                "Plugin {} does not support the enable/disable feature, it will always be enabled if installed.",
                self.metadata.name
            );
            Ok(())
        } else {
            webapp.disable_jars(&self.metadata.jar_files)
        }
    }

    pub fn enable(&self, webapp: &mut Webapp) -> Result<()> {
        info!("Enabling plugin {}", self.metadata.short_name());
        if self.metadata.jar_files.is_empty() {
            debug!(
                "Plugin {} does not support the enable/disable feature, it will always be enabled if installed.",
                self.metadata.name
            );
            Ok(())
        } else {
            webapp.enable_jars(&self.metadata.jar_files)
        }
    }

    pub fn remove_installed_files(&self) -> Result<()> {
        // Remove by decreasing path length to
        // empty directories before trying to remove them.
        let mut to_remove = self.files.clone();
        to_remove.sort_by(|a, b| b.len().partial_cmp(&a.len()).unwrap());
        to_remove.into_iter().try_for_each(|f| {
            let m = PathBuf::from(f.clone());
            if m.is_dir() {
                let is_empty = m.read_dir()?.next().is_none();
                if is_empty {
                    debug!("Removing folder '{}'", f);
                    fs::remove_dir(f).map_err(anyhow::Error::from)
                } else {
                    debug!("Not removing folder '{}' as it's not empty", f);
                    Ok(())
                }
            } else {
                debug!("Removing file '{}'", f);
                fs::remove_file(f).map_err(anyhow::Error::from)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use ::std::fs::read_to_string;
    use assert_json_diff::assert_json_eq;
    use pretty_assertions::assert_eq;
    use tempfile::TempDir;

    use super::*;
    use crate::{
        archive,
        dependency::{Dependencies, PluginDependency},
        plugin::{Metadata, SafePackageName},
        repo_index::Plugin,
        versions::{ArchiveVersion, RudderVersion},
    };

    /// The statuses, as the packaging would redirect them into its snapshot file.
    fn save(d: &Database, w: &mut Webapp) -> String {
        let mut out = Vec::new();
        d.disabled_plugins_save(&mut out, w).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn test_save_plugin_statuses() {
        let temp_dir = TempDir::new().unwrap();
        let (d, mut w) = test_database(&temp_dir);
        assert_eq!(
            save(&d, &mut w),
            fs::read_to_string("./tests/status_backup_file/backup.expected").unwrap()
        );
    }

    /// Set up a database and a webapp over a scratch copy of the test fixtures.
    fn test_database(temp_dir: &TempDir) -> (Database, Webapp) {
        let database_path = temp_dir.path().join("database.json");
        let webapp_path = temp_dir.path().join("webappPath.json");
        fs::copy(
            "tests/status_backup_file/database.json",
            database_path.clone(),
        )
        .unwrap();
        fs::copy("tests/status_backup_file/webapp.xml", webapp_path.clone()).unwrap();
        let webapp = Webapp::new(
            webapp_path,
            RudderVersion::from_path("./tests/versions/rudder-server-version").unwrap(),
        );
        (Database::read(Path::new(&database_path)).unwrap(), webapp)
    }

    #[test]
    fn test_restore_plugin_statuses_round_trip() {
        let temp_dir = TempDir::new().unwrap();
        let (d, mut w) = test_database(&temp_dir);

        let saved = save(&d, &mut w);
        d.enabled_plugins_restore(saved.as_bytes(), &mut w).unwrap();
    }

    #[test]
    fn test_restore_ignores_an_empty_snapshot() {
        let temp_dir = TempDir::new().unwrap();
        let (d, mut w) = test_database(&temp_dir);
        d.enabled_plugins_restore("".as_bytes(), &mut w).unwrap();
    }

    #[test]
    fn test_apply_plugin_status_line_from_backup() {
        let temp_dir = TempDir::new().unwrap();
        let database_path = temp_dir.path().join("database.json");
        let webapp_path = temp_dir.path().join("webappPath.json");
        fs::copy(
            "tests/status_backup_file/database.json",
            database_path.clone(),
        )
        .unwrap();
        fs::copy("tests/status_backup_file/webapp.xml", webapp_path.clone()).unwrap();
        let mut w = Webapp::new(
            webapp_path,
            RudderVersion::from_path("./tests/versions/rudder-server-version").unwrap(),
        );
        let d = Database::read(Path::new(&database_path)).unwrap();
        // Enable >8.1 syntax
        d.apply_plugin_status_line_from_backup("enabled rudder-plugin-dsc", &mut w)
            .unwrap();
        assert!(
            w.jars()
                .unwrap()
                .contains(&"/opt/rudder/share/plugins/dsc/dsc.jar".to_string())
        );

        // Disable >8.1 syntax
        d.apply_plugin_status_line_from_backup("disabled rudder-plugin-dsc", &mut w)
            .unwrap();
        assert!(
            !w.jars()
                .unwrap()
                .contains(&"/opt/rudder/share/plugins/dsc/dsc.jar".to_string())
        );

        // Enable <8.0 syntax
        d.apply_plugin_status_line_from_backup(
            "enabled /opt/rudder/share/plugins/dsc/dsc.jar",
            &mut w,
        )
        .unwrap();
        assert!(
            w.jars()
                .unwrap()
                .contains(&"/opt/rudder/share/plugins/dsc/dsc.jar".to_string())
        );

        // Disable <8.0 syntax
        d.apply_plugin_status_line_from_backup(
            "disabled /opt/rudder/share/plugins/dsc/dsc.jar",
            &mut w,
        )
        .unwrap();
        assert!(
            !w.jars()
                .unwrap()
                .contains(&"/opt/rudder/share/plugins/dsc/dsc.jar".to_string())
        );

        // Unsupported plugin name syntax
        assert!(
            d.apply_plugin_status_line_from_backup("enabled dsc", &mut w)
                .is_err()
        );

        // Unsupported plugin status syntax
        assert!(
            d.apply_plugin_status_line_from_backup("eNabled rudder-plugin-dsc", &mut w)
                .is_err()
        );

        // Non installed plugin
        assert!(
            d.apply_plugin_status_line_from_backup("enabled rudder-plugin-unknown", &mut w)
                .is_err()
        );
    }

    #[test]
    fn test_plugin_database_parsing() {
        let data = read_to_string("./tests/plugin_database_parsing.json")
            .expect("Unable to parse file './tests/pluginèdatabase_parsing.json'");
        let db: Database = serde_json::from_str(&data).unwrap();
        assert_eq!(
            db.plugins["rudder-plugin-aix"].metadata.package_type,
            archive::PackageType::Plugin
        );
        for p in db.plugins {
            println!("{}", p.1.metadata);
        }
    }

    #[test]
    fn test_adding_a_plugin_to_db() {
        use crate::versions;

        fs::copy(
            "./tests/database/plugin_database_update_sample.json",
            "./tests/database/plugin_database_update_sample.json.test",
        )
        .unwrap();
        let mut a = Database::read(Path::new(
            "./tests/database/plugin_database_update_sample.json.test",
        ))
        .unwrap();
        let addon = InstalledPlugin {
            files: vec![String::from("/tmp/my_path")],
            metadata: plugin::Metadata {
                package_type: archive::PackageType::Plugin,
                name: SafePackageName::try_from("my_name").unwrap(),
                description: None,
                version: versions::ArchiveVersion::from_str("0.0.0-0.0").unwrap(),
                build_date: String::from("2023-10-13T10:03:34+00:00"),
                depends: None,
                build_commit: String::from("2abc53fb8b2d1c667a91b1a1da2f941a99872cdf"),
                content: HashMap::from([(
                    String::from("files.txz"),
                    String::from("/opt/rudder/share/plugins"),
                )]),
                jar_files: vec![],
                requires_license: false,
            },
        };
        a.insert(addon.metadata.name.to_string(), addon).unwrap();
        let reference: serde_json::Value = serde_json::from_str(
            &read_to_string("./tests/database/plugin_database_update_sample.json.expected")
                .unwrap(),
        )
        .unwrap();
        let generated: serde_json::Value = serde_json::from_str(
            &read_to_string("./tests/database/plugin_database_update_sample.json.test").unwrap(),
        )
        .unwrap();
        fs::remove_file("./tests/database/plugin_database_update_sample.json.test").unwrap();
        assert_json_eq!(reference, generated);
    }

    fn create_plugin(name: &str, deps: Option<Vec<PluginDependency>>) -> Plugin {
        Plugin {
            path: "...".to_string(),
            metadata: Metadata {
                package_type: archive::PackageType::Plugin,
                name: name.try_into().unwrap(),
                version: ArchiveVersion::from_str("9.2.0-1.0").unwrap(),
                description: None,
                build_date: "".to_string(),
                depends: Some(Dependencies {
                    python: None,
                    binary: None,
                    apt: None,
                    rpm: None,
                    plugin: deps,
                }),
                build_commit: "".to_string(),
                content: HashMap::new(),
                jar_files: vec![],
                requires_license: false,
            },
        }
    }

    fn mock_db_and_webapp(
        installed_plugins: HashMap<String, InstalledPlugin>,
    ) -> (Database, Webapp) {
        let webapp = Webapp::new(PathBuf::new(), RudderVersion::from_str("9.2.0").unwrap());
        let db = Database::new(PathBuf::new(), installed_plugins);
        (db, webapp)
    }

    #[test]
    fn it_resolves_dependencies() {
        let (db, webapp) = mock_db_and_webapp(HashMap::<String, InstalledPlugin>::new());
        let index = RepoIndex {
            latest_update: chrono::Utc::now(),
            index: vec![
                create_plugin(
                    "rudder-plugin-a",
                    Some(vec![PluginDependency::new("rudder-plugin-b")]),
                ),
                create_plugin("rudder-plugin-b", None),
            ],
        };
        let resolved = db
            .resolve_plugins_to_install(
                vec![
                    PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp)
                        .unwrap(),
                ],
                false,
                Some(&index),
                &webapp,
            )
            .packages;
        let expected = vec![
            PlannedPackage::from_cli_arg("rudder-plugin-b", false, Some(&index), &webapp).unwrap(),
            PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp).unwrap(),
        ];
        assert_eq!(resolved, expected);
    }

    #[test]
    fn it_resolves_loop_dependencies() {
        let (db, webapp) = mock_db_and_webapp(HashMap::<String, InstalledPlugin>::new());
        let index = RepoIndex {
            latest_update: chrono::Utc::now(),
            index: vec![
                create_plugin(
                    "rudder-plugin-a",
                    Some(vec![PluginDependency::new("rudder-plugin-b")]),
                ),
                create_plugin(
                    "rudder-plugin-b",
                    Some(vec![PluginDependency::new("rudder-plugin-a")]),
                ),
            ],
        };
        let resolved = db
            .resolve_plugins_to_install(
                vec![
                    PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp)
                        .unwrap(),
                ],
                false,
                Some(&index),
                &webapp,
            )
            .packages;
        let expected = vec![
            PlannedPackage::from_cli_arg("rudder-plugin-b", false, Some(&index), &webapp).unwrap(),
            PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp).unwrap(),
        ];
        assert_eq!(resolved, expected);
    }

    #[test]
    fn it_gives_priority_to_local_rpkg() {
        use std::fs::File;
        use tempfile::TempDir;
        /// Writes a minimal rpkg containing only a `metadata` member, returns its path.
        fn fake_rpkg(dir: &TempDir, name: &str, depends: &[&str]) -> String {
            let metadata = serde_json::json!({
                "type": "plugin",
                "name": name,
                "version": "9.2.0-1.0",
                "build-date": "2026-01-01T00:00:00+00:00",
                "build-commit": "x",
                "content": {},
                "depends": { "plugin": depends },
            })
            .to_string();
            let path = dir.path().join(format!("{name}-9.2.0-1.0.rpkg"));
            let mut builder = ar::Builder::new(File::create(&path).unwrap());
            builder
                .append(
                    &ar::Header::new(b"metadata".to_vec(), metadata.len() as u64),
                    metadata.as_bytes(),
                )
                .unwrap();
            path.to_string_lossy().into_owned()
        }

        let (db, webapp) = mock_db_and_webapp(HashMap::<String, InstalledPlugin>::new());
        let index = RepoIndex {
            latest_update: chrono::Utc::now(),
            index: vec![
                create_plugin(
                    "rudder-plugin-a",
                    Some(vec![PluginDependency::new("rudder-plugin-b")]),
                ),
                create_plugin("rudder-plugin-b", None),
            ],
        };
        let dir = TempDir::new().unwrap();
        let rpkg_path = fake_rpkg(&dir, "rudder-plugin-b", &[]);
        let resolved = db
            .resolve_plugins_to_install(
                vec![
                    PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp)
                        .unwrap(),
                    PlannedPackage::from_cli_arg(&rpkg_path, false, Some(&index), &webapp).unwrap(),
                ],
                false,
                Some(&index),
                &webapp,
            )
            .packages;
        let expected = vec![
            PlannedPackage::from_cli_arg(&rpkg_path, false, Some(&index), &webapp).unwrap(),
            PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp).unwrap(),
        ];
        assert_eq!(resolved, expected);
    }

    #[test]
    fn it_skips_installed_dependencies() {
        let b = create_plugin("rudder-plugin-b", None);
        let (db, webapp) = mock_db_and_webapp(HashMap::from([(
            "rudder-plugin-b".to_string(),
            InstalledPlugin {
                files: vec![],
                metadata: b.metadata.clone(),
            },
        )]));
        let index = RepoIndex {
            latest_update: chrono::Utc::now(),
            index: vec![
                create_plugin(
                    "rudder-plugin-a",
                    Some(vec![PluginDependency::new("rudder-plugin-b")]),
                ),
                b,
            ],
        };
        let resolved = db
            .resolve_plugins_to_install(
                vec![
                    PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp)
                        .unwrap(),
                ],
                false,
                Some(&index),
                &webapp,
            )
            .packages;
        let expected = vec![
            PlannedPackage::from_cli_arg("rudder-plugin-a", false, Some(&index), &webapp).unwrap(),
        ];
        assert_eq!(resolved, expected);
    }

    #[test]
    fn it_resolves_dependencies_between_local_packages_on_offline_install() {
        fn local(name: &str, deps: Option<Vec<PluginDependency>>) -> PlannedPackage {
            PlannedPackage::Local(archive::Rpkg {
                path: PathBuf::from(format!("{name}-9.2.0-1.0.rpkg")),
                metadata: create_plugin(name, deps).metadata,
            })
        }

        let (db, webapp) = mock_db_and_webapp(HashMap::new());
        let a = local(
            "rudder-plugin-a",
            Some(vec![PluginDependency::new("rudder-plugin-b")]),
        );
        let b = local("rudder-plugin-b", None);
        // Offline: no index, b is only available as a local package
        let resolved = db
            .resolve_plugins_to_install(vec![a.clone(), b.clone()], false, None, &webapp)
            .packages;
        assert_eq!(resolved, vec![b, a]);
    }
}
