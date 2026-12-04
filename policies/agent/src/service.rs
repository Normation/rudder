use anyhow::{Context, Result, bail};
use std::fmt;
use std::process::{Command, Stdio};

pub const SERVERD: &str = "rudder-cf-serverd";
#[cfg(unix)]
pub const EXECD: &str = "rudder-cf-execd";
#[cfg(windows)]
pub const EXECD: &str = "RudderAgentD";

enum Action {
    Start,
    Stop,
    Enable,
    Disable,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Enable => "enable",
            Action::Disable => "disable",
        })
    }
}

pub fn start(service: &str) -> Result<()> {
    if std::env::consts::OS == "windows" {
        windows(service, Action::Start)
    } else {
        systemd(service, Action::Start)
    }
}

pub fn stop(service: &str) -> Result<()> {
    if std::env::consts::OS == "windows" {
        windows(service, Action::Stop)
    } else {
        systemd(service, Action::Stop)
    }
}

fn systemd(service: &str, action: Action) -> Result<()> {
    use std::process::Command;
    let mut c = Command::new("systemctl");
    match action {
        Action::Start => c.args(["start", "--", service]),
        Action::Stop => c.args(["stop", "--", service]),
        Action::Enable => c.args(["enable", "--", service]),
        Action::Disable => c.args(["disable", "--", service]),
    };
    let status = c.status().with_context(|| format!("Could not run {c:?}"))?;
    if !status.success() {
        bail!("{c:?} failed ({status})")
    }
    Ok(())
}

fn windows(service: &str, action: Action) -> Result<()> {
    // Take the powershell path from System32
    let path = match std::env::var_os("SystemRoot").map(|root| {
        std::path::Path::new(&root)
            .join("System32")
            .join(r"WindowsPowerShell\v1.0\powershell.exe")
    }) {
        Some(p) => p,
        None => bail!("Could not find powershell.exe path from the SystemRoot ENV"),
    };
    let mut c = Command::new(path);
    let script = match action {
        Action::Start => format!("Start-Service -Name '{service}' -ErrorAction Stop"),
        Action::Stop => format!("Stop-Service -Name '{service}' -ErrorAction Stop"),
        Action::Enable => {
            format!("Set-Service -Name '{service}' -StartupType Automatic -ErrorAction Stop")
        }
        Action::Disable => {
            format!("Set-Service -Name '{service}' -StartupType Disabled -ErrorAction Stop")
        }
    };
    c.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    let out = c
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("Could not run {c:?}"))?;
    if !out.status.success() {
        bail!("{action} service '{service}' failed: {:?}", out)
    }
    Ok(())
}
