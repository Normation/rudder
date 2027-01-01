// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2024 Normation SAS

/// Implementation of Linux package manager interactions.
///
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[cfg(any(feature = "apt", feature = "apt-compat"))]
use crate::package_manager::apt::AptPackageManager;
use crate::{
    RebootBehavior,
    campaign::FullCampaignType,
    output::ResultOutput,
    package_manager::{yum::YumPackageManager, zypper::ZypperPackageManager},
};
#[cfg(unix)]
use rudder_module_type::os_release::OsRelease;
use std::str::FromStr;

#[cfg(any(feature = "apt", feature = "apt-compat"))]
mod apt;
#[cfg(any(windows, test))]
#[cfg_attr(not(windows), allow(dead_code))]
mod chocolatey;
mod rpm;
#[cfg(windows)]
mod windows_update_agent;
mod yum;
mod zypper;
#[cfg(windows)]
use crate::package_manager::chocolatey::ChocolateyPackageManager;
#[cfg(windows)]
use crate::package_manager::windows_update_agent::WindowsUpdateAgent as WUAPackageManager;
use crate::systemd::{systemd_reboot, systemd_restart_services};

/// Packages indexed by (name, arch).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PackageList {
    // This structure allows querying the presence of a package efficiently
    pub(crate) inner: HashMap<PackageId, PackageInfo>,
}

/// Details of a package (installed or available) in a package manager context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageInfo {
    pub(crate) version: String,
    pub(crate) from: String,
    pub(crate) source: PackageManager,
    pub(crate) details: Option<String>,
}

impl PackageList {
    pub fn new(list: HashMap<PackageId, PackageInfo>) -> Self {
        Self { inner: list }
    }

    pub fn diff(&self, new: Self) -> Vec<PackageDiff> {
        let mut changes = vec![];

        for (p, info) in &self.inner {
            if !new.inner.contains_key(p) {
                let action = PackageDiff {
                    id: p.clone(),
                    old_version: Some(info.version.clone()),
                    new_version: None,
                    action: PackageAction::Removed,
                    details: None,
                };
                changes.push(action);
            }
        }

        for (p, info) in new.inner {
            match self.inner.get(&p) {
                None => {
                    let action = PackageDiff {
                        id: p.clone(),
                        new_version: Some(info.version),
                        old_version: None,
                        action: PackageAction::Added,
                        details: info.details,
                    };
                    changes.push(action);
                }
                Some(i) if i.version == info.version => continue,
                Some(i) if i.version.is_empty() && info.version.is_empty() => continue,
                Some(i) => {
                    let action = PackageDiff {
                        id: p.clone(),
                        new_version: Some(info.version),
                        old_version: Some(i.version.clone()),
                        action: PackageAction::Updated,
                        details: info.details,
                    };
                    changes.push(action);
                }
            }
        }

        changes
    }

    pub fn augment_with_details(self, details: &Option<HashMap<PackageId, String>>) -> Self {
        match details {
            None => self,
            Some(d) => {
                let mut inner: HashMap<PackageId, PackageInfo> = HashMap::new();
                for (k, v) in self.inner {
                    let info = if let Some(x) = d.get(&k) {
                        PackageInfo {
                            details: Some(x.clone()),
                            ..v
                        }
                    } else {
                        v
                    };
                    let _ = inner.insert(k, info);
                }
                Self { inner }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct PackageDiff {
    #[serde(flatten)]
    pub id: PackageId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_version: Option<String>,
    pub action: PackageAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackageAction {
    Removed,
    Added,
    Updated,
    PendingInstall,
}

/// The description of a package to manage
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageSpec {
    name: String,
    // None means any
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    // None means any
    #[serde(skip_serializing_if = "Option::is_none")]
    architecture: Option<String>,
}

impl PackageSpec {
    #[allow(dead_code)]
    pub fn new(name: String, version: Option<String>, architecture: Option<String>) -> Self {
        Self {
            name,
            version,
            architecture,
        }
    }
}

/// We consider packages with the same name but different arch as different packages.
///
/// All other package properties are considered variable (version, repo, etc.).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PackageId {
    name: String,
    /// We don't need to know about the architecture, we use each package manager's
    /// arch names as is.
    arch: String,
}

impl PackageId {
    pub fn new(name: String, arch: String) -> Self {
        Self { name, arch }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackageManager {
    #[serde(alias = "dnf")]
    Yum,
    #[serde(alias = "apt_get")]
    Apt,
    Zypper,
    Rpm,
    WindowsUpdateAgent,
    Chocolatey,
}

impl FromStr for PackageManager {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        Ok(match s {
            "yum" | "dnf" => PackageManager::Yum,
            "apt" | "apt_get" => PackageManager::Apt,
            "zypper" => PackageManager::Zypper,
            "rpm" => PackageManager::Rpm,
            "windows_update_agent" | "windows-update-agent" => PackageManager::WindowsUpdateAgent,
            "chocolatey" => PackageManager::Chocolatey,
            _ => bail!("Unknown package manager: {}", s),
        })
    }
}

impl PackageManager {
    pub fn get(self) -> Result<Box<dyn UpdateManager>> {
        Ok(match self {
            PackageManager::Yum => Box::new(YumPackageManager::new()?),
            PackageManager::Apt => {
                #[cfg(any(feature = "apt", feature = "apt-compat"))]
                {
                    let os_release = OsRelease::new()?;
                    Box::new(AptPackageManager::new(&os_release)?)
                }
                #[cfg(not(any(feature = "apt", feature = "apt-compat")))]
                {
                    bail!("This module was not build with APT support")
                }
            }
            PackageManager::Zypper => Box::new(ZypperPackageManager::new()?),
            PackageManager::WindowsUpdateAgent => {
                #[cfg(target_os = "windows")]
                {
                    Box::new(WUAPackageManager::new()?)
                }
                #[cfg(not(target_os = "windows"))]
                {
                    bail!("This module was not build with windows support")
                }
            }
            PackageManager::Chocolatey => {
                #[cfg(target_os = "windows")]
                {
                    Box::new(ChocolateyPackageManager::new()?)
                }
                #[cfg(not(target_os = "windows"))]
                {
                    bail!("This module was not build with windows support")
                }
            }
            _ => bail!("This package manager does not provide patch management features"),
        })
    }

    /// Only used in CLI mode
    pub fn detect() -> Result<Self> {
        #[cfg(target_os = "windows")]
        {
            Ok(Self::WindowsUpdateAgent)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let os_release = OsRelease::new()?;
            let id = os_release.id.as_str();
            Ok(match id {
                "debian" | "ubuntu" => Self::Apt,
                "fedora" | "centos" | "rhel" | "rocky" | "ol" | "almalinux" | "amzn" => Self::Yum,
                "sles" | "sled" => Self::Zypper,
                _ => bail!("Unknown package manager for OS: '{}'", id),
            })
        }
    }

    /// Split by line and null char, remove empty lines.
    fn parse_services(i: &[String]) -> Vec<String> {
        i.iter()
            .flat_map(|l| l.split('\n'))
            .flat_map(|l| l.split('\0'))
            .flat_map(|s| match s.trim() {
                "" => None,
                // Apparently it can happen on CentOS7, very likely a bug. See #26194.
                ".service" => None,
                // Ignore yum warning (see #28896).
                s if s.contains(" ") => None,
                service => Some(service.to_string()),
            })
            .collect()
    }
}

/// A generic interface of a package manager
pub trait UpdateManager {
    /// Update the package cache
    fn update_cache(&mut self) -> ResultOutput<()> {
        ResultOutput::new(Ok(()))
    }

    /// List installed packages
    ///
    /// It doesn't use a cache and queries the package manager directly.
    fn list_installed(&mut self) -> ResultOutput<PackageList>;

    /// Upgrade specific packages
    fn upgrade(
        &mut self,
        update_type: &FullCampaignType,
    ) -> ResultOutput<Option<HashMap<PackageId, String>>>;

    /// Is a reboot pending?
    fn reboot_pending(&self) -> ResultOutput<bool>;

    /// Reboot the system immediately
    fn reboot(&self, _options: &RebootBehavior) -> ResultOutput<()> {
        systemd_reboot()
    }

    /// List the services to restart
    fn services_to_restart(&self) -> ResultOutput<Vec<String>>;

    /// Restart the services that need it
    fn restart_services(&self) -> ResultOutput<()> {
        let res = self.services_to_restart();
        match res.inner {
            Ok(ref s) => ResultOutput::new_output(Ok(()), res.stdout, res.stderr)
                .step(systemd_restart_services(s)),
            Err(e) => ResultOutput::new_output(Err(e), res.stdout, res.stderr),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn it_diffs_package_lists() {
        let mut old = HashMap::new();
        old.insert(
            PackageId::new("mesa-vulkan-drivers".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "22.1.2-1.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        old.insert(
            PackageId::new("mesa-libxatracker".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "22.1.2-1.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        old.insert(
            PackageId::new("gtksourceview5".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "5.4.2-1.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        old.insert(
            PackageId::new("gnome-software".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "42.2-4.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        old.insert(
            PackageId::new("google-chrome-stable".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "103.0.5060.53-1".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );

        let mut new = HashMap::new();
        new.insert(
            PackageId::new("libxslt".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "1.1.35-2.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        new.insert(
            PackageId::new("mesa-libxatracker".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "22.1.2-1.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        new.insert(
            PackageId::new("gtksourceview5".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "5.5.2-1.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        new.insert(
            PackageId::new("gnome-software".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "42.2-4.fc36".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );
        new.insert(
            PackageId::new("google-chrome-stable".to_string(), "x86_64".to_string()),
            PackageInfo {
                version: "103.0.5060.53-1".to_string(),
                from: "".to_string(),
                source: PackageManager::Yum,
                details: None,
            },
        );

        let old_p = PackageList { inner: old };
        let new_p = PackageList { inner: new };

        let mut reference = vec![
            PackageDiff {
                id: PackageId::new("mesa-vulkan-drivers".to_string(), "x86_64".to_string()),
                old_version: Some("22.1.2-1.fc36".to_string()),
                new_version: None,
                action: PackageAction::Removed,
                details: None,
            },
            PackageDiff {
                id: PackageId::new("gtksourceview5".to_string(), "x86_64".to_string()),
                old_version: Some("5.4.2-1.fc36".to_string()),
                new_version: Some("5.5.2-1.fc36".to_string()),
                action: PackageAction::Updated,
                details: None,
            },
            PackageDiff {
                id: PackageId::new("libxslt".to_string(), "x86_64".to_string()),
                old_version: None,
                new_version: Some("1.1.35-2.fc36".to_string()),
                action: PackageAction::Added,
                details: None,
            },
        ];

        let mut result = old_p.diff(new_p);
        result.sort();
        reference.sort();

        assert_eq!(result, reference);
    }

    #[test]
    fn test_parse_services() {
        let i = vec![
            "".to_string(),
            "foo  ".to_string(),
            " bar\r\n".to_string(),
            "baz.service\nbiz.service".to_string(),
            ".service".to_string(),
            "ser1\0ser2".to_string(),
            "".to_string(),
            " ".to_string(),
            "A little error!".to_string(),
            "A bigger error\non multiple lignes".to_string(),
        ];
        std::assert_eq!(
            PackageManager::parse_services(&i),
            vec!["foo", "bar", "baz.service", "biz.service", "ser1", "ser2"]
        );
    }
}
