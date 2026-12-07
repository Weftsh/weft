//! runc's command line, each call keeping what runc knows of its containers in a `state` folder of its own.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

/// Whether runc can be run here, and `cgroups` (`/weft`) is a cgroup path a container's own can be made under.
pub(crate) fn usable(cgroups: &str) -> std::io::Result<()> {
    let version = Command::new("runc").arg("--version").stdin(Stdio::null()).output();
    if !version.is_ok_and(|output| output.status.success()) {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "runc is not installed"));
    }
    if !cgroups.starts_with('/') || cgroups.contains("..") {
        return Err(std::io::Error::other(format!("`{cgroups}` is not a cgroup path")));
    }
    Ok(())
}

pub(crate) fn runc(state: &Path) -> Command {
    let mut command = Command::new("runc");
    command.arg("--root").arg(state).stdin(Stdio::null());
    command
}

/// Runs runc, answering what it printed, or what it said went wrong.
pub(crate) fn call(state: &Path, args: &[&str]) -> Result<String, String> {
    let output = runc(state).args(args).output().map_err(|e| format!("cannot run runc: {e}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
}

/// Every container runc knows in `state`, with its status (`running`, `stopped`, `created`, `paused`).
pub(crate) fn list(state: &Path) -> Result<BTreeMap<String, String>, String> {
    let json = call(state, &["list", "--format", "json"])?;
    let all: Option<Vec<serde_json::Value>> = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let status = |c: &serde_json::Value| -> Option<(String, String)> {
        Some((c.get("id")?.as_str()?.to_owned(), c.get("status")?.as_str()?.to_owned()))
    };
    Ok(all.unwrap_or_default().iter().filter_map(status).collect())
}

/// A word the shell reads as itself, whatever is in it: `'...'`, with any `'` closed, escaped and reopened.
pub(crate) fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_a_word_so_the_shell_reads_it_whole() {
        assert_eq!(quote("/var/lib/weft"), "'/var/lib/weft'");
        assert_eq!(quote("it's here"), "'it'\\''s here'");
        let said = Command::new("sh")
            .arg("-c")
            .arg(format!("printf %s {}", quote("a 'b' $c; `d`")))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&said.stdout), "a 'b' $c; `d`");
    }
}
