use crate::Output;
use anyhow::{Context, Result, bail};
use std::fmt;
use std::process::{Command, ExitCode, Stdio};

pub const AGENT: &str = "rudder-agent";
pub const SERVERD: &str = "rudder-cf-serverd";
#[cfg(unix)]
pub const EXECD: &str = "rudder-cf-execd";
#[cfg(windows)]
pub const EXECD: &str = "RudderAgentD";

pub enum Action {
    Start,
    Stop,
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Action::Start => "start",
            Action::Stop => "stop",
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

/// `systemctl -q is-enabled`: true when the unit starts at boot
/// (exit 0 also covers static/indirect/alias, same as the bash check)
pub fn is_enabled(service: &str) -> Result<bool> {
    let mut c = Command::new("systemctl");
    c.args(["-q", "is-enabled", "--", service]);
    let status = c.status().with_context(|| format!("Could not run {c:?}"))?;
    Ok(status.success())
}

/// `systemctl status`, output inherited. Returns systemctl's exit code as is:
/// 3 (inactive) is a result, not an error.
pub fn status(service: &str) -> Result<ExitCode> {
    let mut c = Command::new("systemctl");
    c.args(["status", "-q", "--", service]);
    // status() prints directly to terminal
    let status = c.status().with_context(|| format!("Could not run {c:?}"))?;
    Ok(match status.code() {
        Some(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        None => ExitCode::FAILURE,
    })
}

pub fn run_action(out: &Output, name: &str, action: Action) -> Result<ExitCode> {
    let spinner = out.spinner(&format!("{} service {name}...", action));
    let result = match action {
        Action::Start => start(name),
        Action::Stop => stop(name),
    };
    match (&result, spinner) {
        (Ok(_), Some(s)) => s.stop_with_symbol("✓"),
        (Err(_), Some(s)) => s.stop_with_symbol("❌"),
        (Ok(_), None) => out.ok(&format!("{action} service {name} succeeded")),
        (Err(_), None) => {}
    }
    match result {
        Ok(_) => Ok(ExitCode::SUCCESS),
        Err(e) => {
            out.error(&format!("{e:#}"));
            Ok(ExitCode::FAILURE)
        }
    }
}

fn systemd(service: &str, action: Action) -> Result<()> {
    use std::process::Command;
    let mut c = Command::new("systemctl");
    match action {
        Action::Start => c.args(["start", "--", service]),
        Action::Stop => c.args(["stop", "--", service]),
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
