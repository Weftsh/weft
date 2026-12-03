//! The tests of `weft-adapter-runc` make real containers, with cgroups, so they run as root: as they are when
//! the gates run as root, and under `sudo -n` when they do not (GitHub's runners, which allow it). A laptop
//! with neither, or without runc, leaves that crate out, loudly; CI fails.

use std::process::Command;

use crate::gates::has_tool;

/// The crate whose tests make containers.
pub(crate) const CRATE: &str = "weft-adapter-runc";

/// How its tests run here.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AsRoot {
    /// The gates are root: like every other crate's.
    Already,
    /// Under this command, which cargo runs each test binary with.
    Under(&'static str),
}

pub(crate) fn as_root() -> Result<AsRoot, String> {
    if !has_tool("runc", &["--version"]) {
        return Err("runc is not installed".to_owned());
    }
    if Command::new("id").arg("-u").output().is_ok_and(|out| out.stdout.trim_ascii() == b"0") {
        return Ok(AsRoot::Already);
    }
    if has_tool("sudo", &["-n", "true"]) {
        return Ok(AsRoot::Under("sudo -n -E"));
    }
    Err("they make containers, which takes root or sudo without a password".to_owned())
}

/// The variable cargo reads a test runner from for this machine's own target (`rustc -vV`'s host).
pub(crate) fn runner_variable() -> Result<String, String> {
    let output = Command::new("rustc").arg("-vV").output().map_err(|e| format!("cannot run rustc: {e}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let host = text.lines().find_map(|line| line.strip_prefix("host: ")).ok_or("rustc names no host")?;
    Ok(format!("CARGO_TARGET_{}_RUNNER", host.trim().to_uppercase().replace(['-', '.'], "_")))
}
