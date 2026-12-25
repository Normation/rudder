// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2023 Normation SAS

use core::fmt;
use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, *},
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, Ok, Result, anyhow, bail};
use ar::Archive;
use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::{
    DONT_RUN_POSTINST_ENV_VAR, PACKAGE_SCRIPTS_ARCHIVE, RepoIndex, Repository, TMP_PLUGINS_FOLDER,
    database::{Database, InstalledPlugin, UninstallMode},
    plugin::{Metadata, SafePackageName},
    repo_index::Plugin,
    versions::ArchiveVersion,
    webapp::Webapp,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageSource {
    Path(PathBuf),
    Name(String),
}

impl FromStr for PackageSource {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, anyhow::Error> {
        if s.ends_with(".rpkg") || s.contains('/') {
            let p = PathBuf::from(s);
            if !p.exists() {
                bail!("The {} plugin file does not exist", s)
            }
            Ok(PackageSource::Path(p))
        } else {
            Ok(PackageSource::Name(s.to_owned()))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlannedPackage {
    Local(Rpkg),
    Remote(Plugin),
}

impl PlannedPackage {
    pub fn from_cli_arg(
        cli_input: &str,
        force: bool,
        index: Option<&RepoIndex>,
        webapp: &Webapp,
    ) -> Result<Self> {
        let (raw_name, version) = match cli_input.split_once(':') {
            Some((n, v)) => (n, Some(ArchiveVersion::from_str(v)?)),
            None => (cli_input, None),
        };
        Self::new(
            PackageSource::from_str(raw_name)?,
            version,
            force,
            index,
            webapp,
        )
    }

    pub fn new(
        source: PackageSource,
        version: Option<ArchiveVersion>,
        force: bool,
        index: Option<&RepoIndex>,
        webapp: &Webapp,
    ) -> Result<Self, anyhow::Error> {
        match &source {
            PackageSource::Name(name) => {
                let index = match index {
                    Some(i) => i,
                    None => bail!(
                        "Can not resolve non local packages without repository index. Run `rudder package update` and retry"
                    ),
                };
                let plugin = match (&version, force) {
                    (Some(v), true) => index.any_matching_plugin(name, v).ok_or(anyhow!(
                        "Could not find any plugin matching '{}:{}'",
                        name,
                        v,
                    )),
                    (Some(v), false) => index
                        .matching_compatible_plugin(&webapp.version, name, v)
                        .ok_or(anyhow!(
                            "Could not find any compatible plugin matching '{}:{}'",
                            name,
                            v,
                        )),
                    (None, _) => index
                        .latest_compatible_plugin(&webapp.version, name)
                        .ok_or(anyhow!("Could not find any compatible '{}' plugin", name)),
                }?;
                Ok(PlannedPackage::Remote(plugin.to_owned()))
            }
            PackageSource::Path(p) => {
                let rpkg = Rpkg::try_from(p.to_owned())?;
                Ok(PlannedPackage::Local(rpkg))
            }
        }
    }

    pub fn get_metadata(&self) -> &Metadata {
        match self {
            Self::Local(l) => &l.metadata,
            Self::Remote(r) => &r.metadata,
        }
    }

    // version and force are not needed as we do not handle versions in the dependencies.
    pub fn get_plugin_dependencies(
        &self,
        installed: &HashMap<String, InstalledPlugin>,
        locals: &HashMap<SafePackageName, PlannedPackage>,
        index: Option<&RepoIndex>,
        webapp: &Webapp,
    ) -> Result<Vec<PlannedPackage>, anyhow::Error> {
        let mut visited = HashSet::from([self.get_metadata().name.clone()]);
        let mut r = Vec::new();
        self.collect_dependencies(installed, locals, &mut visited, &mut r, index, webapp)?;
        Ok(r)
    }

    fn collect_dependencies(
        &self,
        installed: &HashMap<String, InstalledPlugin>,
        locals: &HashMap<SafePackageName, PlannedPackage>,
        visited: &mut HashSet<SafePackageName>,
        out: &mut Vec<PlannedPackage>,
        index: Option<&RepoIndex>,
        webapp: &Webapp,
    ) -> Result<(), anyhow::Error> {
        let depends = self.get_metadata().depends.as_ref();
        let deps = depends
            .and_then(|d| d.plugin.as_deref())
            .unwrap_or_default();
        for i in deps {
            // Skip already install packages
            if installed.contains_key(i.as_ref()) {
                continue;
            }
            let name = SafePackageName::try_from(i.as_ref())?;
            // Skip already inserted packages
            if !visited.insert(name.clone()) {
                continue;
            }
            // A local package takes priority over the index
            let pp = match locals.get(&name) {
                Some(local) => local.clone(),
                None => {
                    let source = PackageSource::Name(i.as_ref().to_owned());
                    PlannedPackage::new(source, None, false, index, webapp)?
                }
            };
            pp.collect_dependencies(installed, locals, visited, out, index, webapp)?;
            // Add the main package at the end
            out.push(pp);
        }
        Ok(())
    }

    // WARNING the dependencies are looked up from the local index which is not signed
    pub fn fetch(&self, repository: &Repository) -> Result<Rpkg> {
        match self {
            PlannedPackage::Local(l) => Ok(l.clone()),
            PlannedPackage::Remote(r) => {
                let dest =
                    Path::new(TMP_PLUGINS_FOLDER).join(Path::new(&r.path).file_name().ok_or_else(
                        || anyhow!("Could not retrieve filename from path '{}'", r.path),
                    )?);

                // Download target rpkg
                repository.download(&r.path, &dest)?;
                Rpkg::try_from(dest)
            }
        }
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug, Clone, Copy)]
pub enum PackageType {
    #[serde(rename = "plugin")]
    Plugin,
}

impl fmt::Display for PackageType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PackageType::Plugin => write!(f, "plugin"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PackageScript {
    Postinst,
    Postrm,
    Preinst,
    Prerm,
}

impl fmt::Display for PackageScript {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PackageScript::Postinst => write!(f, "postinst"),
            PackageScript::Postrm => write!(f, "postrm"),
            PackageScript::Preinst => write!(f, "preinst"),
            PackageScript::Prerm => write!(f, "prerm"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PackageScriptArg {
    Install,
    Upgrade,
    None,
}

impl fmt::Display for PackageScriptArg {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PackageScriptArg::Install => write!(f, "install"),
            PackageScriptArg::Upgrade => write!(f, "upgrade"),
            PackageScriptArg::None => write!(f, ""),
        }
    }
}

/// Joins `relative` onto `prefix`, rejecting entries that would let the
/// result escape `prefix`.
fn safe_join(prefix: &Path, relative: &str) -> Result<PathBuf> {
    let relative = Path::new(relative);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        bail!(
            "Archive entry '{}' has an unsafe path, refusing to install it",
            relative.display()
        );
    }
    Ok(prefix.join(relative))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rpkg {
    pub path: PathBuf,
    pub metadata: Metadata,
}

impl TryFrom<PathBuf> for Rpkg {
    type Error = anyhow::Error;

    fn try_from(path: PathBuf) -> Result<Self, anyhow::Error> {
        Ok(Self {
            metadata: read_metadata(&path.to_string_lossy())?,
            path,
        })
    }
}

impl Rpkg {
    #[cfg(test)]
    pub fn from_path(path: &str) -> Result<Rpkg> {
        Rpkg::try_from(PathBuf::from(path))
    }

    fn get_txz_dst(&self, txz_name: &str) -> Result<PathBuf> {
        // Build the destination path
        if txz_name == PACKAGE_SCRIPTS_ARCHIVE {
            return Ok(self.metadata.scripts_dir());
        }
        let dst =
            self.metadata.content.get(txz_name).ok_or_else(|| {
                anyhow!("txz member '{txz_name}' is missing from metadata content")
            })?;
        Ok(PathBuf::from(dst.to_string()))
    }

    fn get_archive_installed_files(&self) -> Result<Vec<String>> {
        let mut txz_names = self.get_txz_list()?;
        txz_names.retain(|x| x != PACKAGE_SCRIPTS_ARCHIVE);
        let f = txz_names
            .iter()
            .map(|x| self.get_absolute_file_list_of_txz(x))
            .collect::<Result<Vec<_>>>()?;
        Ok(f.into_iter().flatten().collect::<Vec<String>>())
    }

    fn get_txz_list(&self) -> Result<Vec<String>> {
        let mut txz_names = Vec::<String>::new();
        let mut archive = Archive::new(File::open(self.path.clone()).unwrap());
        while let Some(entry_result) = archive.next_entry() {
            let name = str::from_utf8(entry_result?.header().identifier())?.to_string();
            if name.ends_with(".txz") {
                txz_names.push(name);
            }
        }
        Ok(txz_names)
    }

    fn get_relative_file_list_of_txz(&self, txz_name: &str) -> Result<Vec<String>> {
        let mut file_list = Vec::<String>::new();
        let mut archive = Archive::new(File::open(self.path.clone()).unwrap());
        while let Some(entry_result) = archive.next_entry() {
            let txz_archive = entry_result.unwrap();
            let entry_title = str::from_utf8(txz_archive.header().identifier())
                .context("Invalid archive member name")?;
            if entry_title != txz_name {
                continue;
            }
            let mut unxz_archive = Vec::new();
            let mut f = std::io::BufReader::new(txz_archive);
            lzma_rs::xz_decompress(&mut f, &mut unxz_archive)?;
            let mut tar_archive = tar::Archive::new(Cursor::new(unxz_archive));
            tar_archive
                .entries()?
                .filter_map(|e| e.ok())
                .for_each(|entry| {
                    let a = entry
                        .path()
                        .unwrap()
                        .into_owned()
                        .to_string_lossy()
                        .to_string();
                    file_list.push(a);
                })
        }
        Ok(file_list)
    }

    fn get_absolute_file_list_of_txz(&self, txz_name: &str) -> Result<Vec<String>> {
        let prefix = self.get_txz_dst(txz_name)?;
        let relative_files = self.get_relative_file_list_of_txz(txz_name)?;
        relative_files
            .iter()
            .map(|x| safe_join(&prefix, x))
            .map(|p| {
                p.and_then(|y| {
                    y.to_str().map(|z| z.to_owned()).ok_or_else(|| {
                        anyhow!("Archive entry path '{}' is not valid UTF-8", y.display())
                    })
                })
            })
            .collect::<Result<Vec<String>>>()
    }

    fn get_default_extract_folder(&self) -> Result<PathBuf> {
        Ok(self.metadata.content_dir())
    }

    fn get_default_package_scripts_extract_folder(&self) -> Result<PathBuf> {
        Ok(self.metadata.scripts_dir())
    }

    fn unpack_embedded_txz(&self, txz_name: &str, dst_path: PathBuf) -> Result<(), anyhow::Error> {
        debug!(
            "Extracting archive '{}' in folder '{}'",
            txz_name,
            dst_path.display()
        );
        // Loop over ar archive files
        let mut archive = Archive::new(File::open(self.path.clone()).unwrap());
        while let Some(entry_result) = archive.next_entry() {
            let txz_archive = entry_result.unwrap();
            let entry_title = str::from_utf8(txz_archive.header().identifier())
                .context("Invalid archive member name")?;
            if entry_title != txz_name {
                continue;
            }
            let parent = dst_path.parent().unwrap();
            // Verify that the directory structure exists
            fs::create_dir_all(parent).with_context(|| {
                format!("Make sure the folder '{}' exists", parent.to_str().unwrap(),)
            })?;
            // Unpack the txz archive
            let mut unxz_archive = Vec::new();
            let mut f = std::io::BufReader::new(txz_archive);
            lzma_rs::xz_decompress(&mut f, &mut unxz_archive)?;
            let mut tar_archive = tar::Archive::new(Cursor::new(unxz_archive));
            tar_archive.unpack(dst_path)?;
            return Ok(());
        }
        Ok(())
    }

    fn clean_dir(dir: &Path) -> Result<()> {
        match fs::remove_dir_all(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).context(format!("Could not clean the folder '{}'", dir.display(),))
            }
            _ => Ok(()),
        }
    }

    pub fn install(&self, force: bool, db: &mut Database, webapp: &mut Webapp) -> Result<()> {
        debug!("Installing rpkg file '{}'...", self.path.display());
        let is_upgrade = db.plugins.contains_key(&self.metadata.name.to_string());
        // Verify webapp compatibility
        if !webapp.version.is_compatible(&self.metadata.version) && !force {
            bail!(
                "This plugin was built for a Rudder '{}', it is incompatible with your current webapp version '{}'.",
                self.metadata.version.rudder_version,
                webapp.version
            )
        }
        // Verify that dependencies are installed
        if let Some(d) = &self.metadata.depends
            && !(force || d.are_installed(db))
        {
            bail!(
                "Some dependencies are missing, install them before trying to install the plugin."
            )
        }

        if is_upgrade {
            // First uninstall old version, but without running prerm/postrm scripts
            db.uninstall(
                &self.metadata.name.to_string(),
                UninstallMode::Upgrade,
                webapp,
            )?;
        }

        // Clean the plugin package script folder before extracting the files
        let package_script_folder = self.get_default_package_scripts_extract_folder()?;
        debug!(
            "Cleaning the {} folder before extracting the plugin package scripts",
            package_script_folder.display()
        );
        Self::clean_dir(&package_script_folder)?;
        // Extract package scripts
        self.unpack_embedded_txz(PACKAGE_SCRIPTS_ARCHIVE, package_script_folder)?;
        // Run preinst if any
        let arg = if is_upgrade {
            PackageScriptArg::Upgrade
        } else {
            PackageScriptArg::Install
        };
        self.metadata
            .run_package_script(PackageScript::Preinst, arg)?;

        // Clean the plugin default content folder before extracting the files
        let default_extract_folder = self.get_default_extract_folder()?;
        debug!(
            "Cleaning the {} folder before extracting the plugin content",
            default_extract_folder.display()
        );
        Self::clean_dir(&default_extract_folder)?;
        fs::create_dir_all(&default_extract_folder).context(format!(
            "Could not create the default extract folder {} for plugin {}",
            default_extract_folder.display(),
            self.metadata.name
        ))?;
        // Extract archive content
        let keys = self.metadata.content.keys().clone();
        for txz_name in keys {
            self.unpack_embedded_txz(txz_name, self.get_txz_dst(txz_name)?)?
        }
        // Update the plugin index file to track installed files
        // We need to add the content section to the metadata to do so
        db.insert(
            self.metadata.name.to_string(),
            InstalledPlugin {
                files: self.get_archive_installed_files()?,
                metadata: self.metadata.clone(),
            },
        )?;
        // Run postinst if any
        if env::var(DONT_RUN_POSTINST_ENV_VAR).is_ok() {
            debug!(
                "Skipping postinstall scripts as {} environment variable is set",
                DONT_RUN_POSTINST_ENV_VAR
            );
        } else {
            let arg = if is_upgrade {
                PackageScriptArg::Upgrade
            } else {
                PackageScriptArg::Install
            };
            self.metadata
                .run_package_script(PackageScript::Postinst, arg)?;
        }
        // Update the webapp xml file if the plugin contains one or more jar file
        debug!("Enabling the associated jars if any");
        webapp.enable_jars(&self.metadata.jar_files)?;
        // We want to restart even if the enabled plugin list does not change
        // as we have modified the plugin files.
        webapp.trigger_restart();
        info!(
            "Plugin {} was successfully installed",
            self.metadata.short_name()
        );
        Ok(())
    }
}

fn read_metadata(path: &str) -> Result<Metadata> {
    let mut archive = Archive::new(File::open(path).unwrap());
    while let Some(entry_result) = archive.next_entry() {
        let mut entry = entry_result.unwrap();
        let mut buffer = String::new();
        let entry_title =
            str::from_utf8(entry.header().identifier()).context("Invalid archive member name")?;
        if entry_title == "metadata" {
            let _ = entry.read_to_string(&mut buffer)?;
            let m: Metadata = serde_json::from_str(&buffer)
                .with_context(|| format!("Failed to parse {path} metadata"))?;
            return Ok(m);
        };
    }
    anyhow::bail!("No metadata found in {}", path);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn test_safe_join_rejects_path_traversal() {
        let prefix = Path::new("/opt/rudder/share");
        assert!(safe_join(prefix, "../../../../etc/cron.d/persistence").is_err());
        assert!(safe_join(prefix, "foo/../../bar").is_err());
    }

    #[test]
    fn test_safe_join_rejects_absolute_path() {
        let prefix = Path::new("/opt/rudder/share");
        assert!(safe_join(prefix, "/etc/cron.d/persistence").is_err());
    }

    #[test]
    fn test_safe_join_accepts_normal_relative_path() {
        let prefix = Path::new("/opt/rudder/share");
        assert_eq!(
            safe_join(prefix, "python/glpi.py").unwrap(),
            PathBuf::from("/opt/rudder/share/python/glpi.py")
        );
    }

    #[test]
    fn test_read_metadata_rejects_non_utf8_member_name() {
        // An `.rpkg` (ar archive) with a member name that isn't valid UTF-8
        let dir = tempdir().unwrap();
        let path = dir.path().join("non-utf8-member.rpkg");
        {
            let file = File::create(&path).unwrap();
            let mut builder = ar::Builder::new(file);
            let data = b"not metadata";
            let header = ar::Header::new(vec![0xFF, 0xFE], data.len() as u64);
            builder.append(&header, &data[..]).unwrap();
        }
        assert!(read_metadata(path.to_str().unwrap()).is_err());
    }

    #[test]
    fn test_read_rpkg_metadata() {
        assert!(read_metadata("./tests/malformed_metadata.rpkg").is_err());
        assert!(read_metadata("./tests/without_metadata.rpkg").is_err());
        read_metadata("./tests/with_metadata.rpkg").unwrap();
    }

    #[test]
    fn test_get_relative_file_list_of_txz() {
        let r = Rpkg::from_path("./tests/archive/rudder-plugin-notify-8.0.0-2.2.rpkg").unwrap();
        assert_eq!(
            r.get_relative_file_list_of_txz("files.txz").unwrap(),
            vec![
                "share/",
                "share/python/",
                "share/python/glpi.py",
                "share/python/notifyd.py"
            ]
        );
        assert_eq!(
            r.get_relative_file_list_of_txz("scripts.txz").unwrap(),
            vec!["postinst"]
        );
    }

    #[test]
    fn test_get_absolute_file_list_of_txz() {
        let r = Rpkg::from_path("./tests/archive/rudder-plugin-notify-8.0.0-2.2.rpkg").unwrap();
        assert_eq!(
            r.get_absolute_file_list_of_txz("files.txz").unwrap(),
            vec![
                "/opt/rudder/share/",
                "/opt/rudder/share/python/",
                "/opt/rudder/share/python/glpi.py",
                "/opt/rudder/share/python/notifyd.py"
            ]
        );
        assert_eq!(
            r.get_absolute_file_list_of_txz("scripts.txz").unwrap(),
            vec!["/var/rudder/packages/rudder-plugin-notify/postinst"]
        );
    }

    #[test]
    fn test_get_txz_dst_missing_from_metadata_content_is_an_error() {
        let mut r = Rpkg::from_path("./tests/archive/rudder-plugin-notify-8.0.0-2.2.rpkg").unwrap();
        // Simulate an `.rpkg` whose physical `.txz` archive members disagree with the
        // declared `metadata.content` map.
        r.metadata.content.remove("files.txz");
        assert!(r.get_txz_dst("files.txz").is_err());
    }

    #[test]
    fn test_get_archive_installed_files() {
        let r = Rpkg::from_path("./tests/archive/rudder-plugin-notify-8.0.0-2.2.rpkg").unwrap();
        assert_eq!(
            r.get_archive_installed_files().unwrap(),
            vec![
                "/opt/rudder/share/",
                "/opt/rudder/share/python/",
                "/opt/rudder/share/python/glpi.py",
                "/opt/rudder/share/python/notifyd.py"
            ]
        );
    }

    #[test]
    fn test_extract_txz_from_rpkg() {
        let bind;
        let r = Rpkg::from_path("./tests/archive/rudder-plugin-notify-8.0.0-2.2.rpkg").unwrap();
        let expected_dir_content = "./tests/archive/expected_dir_content";
        let d = tempdir().unwrap().keep();
        let effective_target = {
            let real_unpack_target = r.get_txz_dst("files.txz").unwrap();
            let trimmed = Path::new(&real_unpack_target).strip_prefix("/").unwrap();
            bind = d.join(trimmed);
            bind.to_str().unwrap()
        };
        r.unpack_embedded_txz("files.txz", PathBuf::from(effective_target))
            .unwrap();
        assert!(!dir_diff::is_different(effective_target, expected_dir_content).unwrap());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn test_extract_broken_archive() {
        let r = Rpkg::from_path("./tests/archive/broken-archive.rpkg").unwrap();
        assert!(
            r.unpack_embedded_txz("files.txz", tempdir().unwrap().keep())
                .is_err()
        );
    }
}
