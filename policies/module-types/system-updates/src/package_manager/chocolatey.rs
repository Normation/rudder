// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Normation SAS

use std::collections::HashMap;
use std::process::Command;

use anyhow::{Result, anyhow, bail};
use choco::choco::{
    AvailablePackage, ChocoRunner,
    commands::{ChocoCommand, InstallPackage, ListInstalledPackages, ListOutdatedPackages},
};
use choco::parameters::RudderPackageVersion;

use crate::{
    RebootBehavior,
    campaign::{CampaignTarget, FullCampaignType},
    output::{CommandBehavior, CommandCapture, ResultOutput},
    package_manager::{
        PackageId, PackageInfo, PackageList, PackageManager, PackageSpec, UpdateManager,
    },
};

/// Registry locations whose presence means a reboot is pending, as checked by chocolatey itself.
const PENDING_REBOOT_QUERIES: [&[&str]; 3] = [
    &[r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending"],
    &[r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired"],
    &[
        r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager",
        "/v",
        "PendingFileRenameOperations",
    ],
];

pub struct ChocolateyPackageManager {
    runner: ChocoRunner,
}

impl ChocolateyPackageManager {
    pub fn new() -> Result<ChocolateyPackageManager> {
        Ok(ChocolateyPackageManager {
            runner: ChocoRunner::new(),
        })
    }

    // Packages are upgraded one by one, so that a failure does not prevent the other upgrades.
    fn run_upgrades(
        &self,
        mut r: ResultOutput<Option<HashMap<PackageId, String>>>,
        commands: &[InstallPackage],
    ) -> ResultOutput<Option<HashMap<PackageId, String>>> {
        if commands.is_empty() {
            r.stdout("No package to upgrade".to_string());
            return r;
        }
        let mut failures = 0;
        for c in commands {
            r.stdout(format!("cmd: choco {}", c.args().join(" ")));
            if let Err(e) = self.runner.run(c) {
                failures += 1;
                r.stderr(format!("{e:#}"));
            }
        }
        if failures > 0 {
            return r.into_err(anyhow!(
                "{failures} of {} chocolatey package upgrades failed",
                commands.len()
            ));
        }
        r
    }
}

fn is_excluded(name: &str, exclude: &[PackageSpec]) -> bool {
    exclude.iter().any(|e| e.name.eq_ignore_ascii_case(name))
}

fn system_upgrade_commands(
    outdated: &[AvailablePackage],
    exclude: &[PackageSpec],
) -> Result<Vec<InstallPackage>> {
    outdated
        .iter()
        .filter(|p| !p.pinned && !is_excluded(&p.name, exclude))
        .map(|p| InstallPackage::new(&p.name, RudderPackageVersion::Latest, vec![]))
        .collect()
}

fn software_upgrade_commands(
    packages: &[PackageSpec],
    exclude: &[PackageSpec],
) -> Result<Vec<InstallPackage>> {
    let mut commands = Vec::new();
    for p in packages.iter().filter(|p| !is_excluded(&p.name, exclude)) {
        if let Some(ref a) = p.architecture {
            bail!(
                "Architecture selection is not supported with chocolatey, got '{a}' for package '{}'",
                p.name
            );
        }
        let version = match p.version {
            Some(ref v) => RudderPackageVersion::Exact(v.clone()),
            None => RudderPackageVersion::Latest,
        };
        commands.push(InstallPackage::new(
            &p.name,
            version,
            vec!["--fail-on-not-installed".to_string()],
        )?);
    }
    Ok(commands)
}

impl UpdateManager for ChocolateyPackageManager {
    fn list_installed(&mut self) -> ResultOutput<PackageList> {
        let installed = self.runner.run(&ListInstalledPackages).map(|packages| {
            let list: HashMap<PackageId, PackageInfo> = packages
                .into_iter()
                .map(|p| {
                    (
                        PackageId::new(p.name, "".to_string()),
                        PackageInfo {
                            version: p.version,
                            from: "".to_string(),
                            source: PackageManager::Chocolatey,
                            details: None,
                        },
                    )
                })
                .collect();
            PackageList::new(list)
        });
        ResultOutput::new(installed)
    }

    fn upgrade(
        &mut self,
        update_type: &FullCampaignType,
    ) -> ResultOutput<Option<HashMap<PackageId, String>>> {
        let r = ResultOutput::new(Ok(None));
        let commands = match update_type.include {
            CampaignTarget::SystemUpdate => self
                .runner
                .run(&ListOutdatedPackages)
                .and_then(|outdated| system_upgrade_commands(&outdated, &update_type.exclude)),
            CampaignTarget::SecurityUpdate => Err(anyhow!(
                "Security updates are not supported with chocolatey, aborting upgrade"
            )),
            CampaignTarget::List(ref p) => software_upgrade_commands(p, &update_type.exclude),
        };
        let commands = match commands {
            Ok(c) => c,
            Err(e) => return r.into_err(e),
        };
        self.run_upgrades(r, &commands)
    }

    fn reboot_pending(&self) -> ResultOutput<bool> {
        let mut r = ResultOutput::new(Ok(false));
        for query in PENDING_REBOOT_QUERIES {
            let mut c = Command::new("reg");
            c.arg("query").args(query);
            let res =
                ResultOutput::command(c, CommandBehavior::OkOnErrorCode, CommandCapture::Stderr);
            r.log_step(&res);
            match res.inner {
                Ok(o) if o.status.success() => {
                    r.inner = Ok(true);
                    return r;
                }
                Ok(_) => continue,
                Err(e) => return r.into_err(e),
            }
        }
        r
    }

    fn services_to_restart(&self) -> ResultOutput<Vec<String>> {
        ResultOutput::new(Ok(vec![]))
    }

    fn reboot(&self, options: &RebootBehavior) -> ResultOutput<()> {
        let mut c = Command::new("shutdown");
        c.args(["/r", "/t", "0"]);
        if options == &RebootBehavior::Force {
            c.arg("/f");
        }
        ResultOutput::command(
            c,
            CommandBehavior::FailOnErrorCode,
            CommandCapture::StdoutStderr,
        )
        .clear_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn outdated(name: &str, pinned: bool) -> AvailablePackage {
        AvailablePackage {
            name: name.to_string(),
            current_version: "1.0.0".to_string(),
            available_version: "2.0.0".to_string(),
            pinned,
        }
    }

    fn spec(name: &str, version: Option<&str>) -> PackageSpec {
        PackageSpec::new(name.to_string(), version.map(String::from), None)
    }

    fn args(commands: Vec<InstallPackage>) -> Vec<Vec<String>> {
        commands.iter().map(|c| c.args()).collect()
    }

    #[test]
    fn system_upgrade_skips_pinned_and_excluded_packages() {
        let packages = [
            outdated("git", false),
            outdated("vim", true),
            outdated("Firefox", false),
        ];
        let commands = system_upgrade_commands(&packages, &[spec("firefox", None)]).unwrap();
        assert_eq!(
            args(commands),
            vec![
                InstallPackage::new("git", RudderPackageVersion::Latest, vec![])
                    .unwrap()
                    .args()
            ]
        );
    }

    #[test]
    fn software_upgrade_targets_requested_versions_of_installed_packages() {
        let packages = [
            spec("git", Some("2.47.0")),
            spec("vim", None),
            spec("curl", None),
        ];
        let commands = software_upgrade_commands(&packages, &[spec("CURL", None)]).unwrap();
        let not_installed = vec!["--fail-on-not-installed".to_string()];
        assert_eq!(
            args(commands),
            vec![
                InstallPackage::new(
                    "git",
                    RudderPackageVersion::Exact("2.47.0".to_string()),
                    not_installed.clone()
                )
                .unwrap()
                .args(),
                InstallPackage::new("vim", RudderPackageVersion::Latest, not_installed)
                    .unwrap()
                    .args(),
            ]
        );
    }

    #[test]
    fn software_upgrade_rejects_architecture() {
        let packages = [PackageSpec::new(
            "git".to_string(),
            None,
            Some("x86".to_string()),
        )];
        let err = software_upgrade_commands(&packages, &[]).unwrap_err();
        assert!(err.to_string().contains("x86"));
    }
}
