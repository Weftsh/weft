//! The tests of `weft-adapter-runc` make real containers, with cgroups, so they run as root: as they are when
//! the gates run as root, and under `sudo -n` when they do not (GitHub's runners, which allow it). A laptop
//! with neither, or without runc or pasta (which joins an image app's network to the server's), leaves that
//! crate out, loudly; CI fails. Its snapshot tests need CRIU too, and
//! the capabilities CRIU needs to save another user's process: a machine without them leaves those tests out,
//! loudly (this cloud sandbox, whose root lacks `CAP_SYS_RESOURCE`); CI installs CRIU and fails without it.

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
    for tool in ["runc", "pasta"] {
        if !has_tool(tool, &["--version"]) {
            return Err(format!("{tool} is not installed"));
        }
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

/// Its snapshot tests, by the module they are in, as nextest and libtest name them.
pub(crate) const SNAPSHOT_TESTS: &str = "snapshot::with_criu::";

/// The capabilities CRIU needs to save another user's process, by their bit (`linux/capability.h`), as the
/// adapter checks them.
const NEEDED: [(u32, &str); 4] =
    [(12, "CAP_NET_ADMIN"), (19, "CAP_SYS_PTRACE"), (21, "CAP_SYS_ADMIN"), (24, "CAP_SYS_RESOURCE")];

/// Whether CRIU can snapshot containers here: installed, and the capabilities it needs within root's reach
/// (the bounding set, which root under sudo has too).
pub(crate) fn snapshots() -> Result<(), String> {
    if !has_tool("criu", &["--version"]) {
        return Err("CRIU is not installed".to_owned());
    }
    let status =
        std::fs::read_to_string("/proc/self/status").map_err(|e| format!("cannot read /proc: {e}"))?;
    let missing = missing(&status).ok_or("cannot read this process's capabilities")?;
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!("root here lacks {}, which CRIU needs to save another user's process", missing.join(" and ")))
}

/// Which capabilities CRIU needs are not in a process's bounding set, from its `/proc/<pid>/status`.
fn missing(status: &str) -> Option<Vec<&'static str>> {
    let bounding = status.lines().find_map(|line| line.strip_prefix("CapBnd:"))?;
    let bounding = u64::from_str_radix(bounding.trim(), 16).ok()?;
    Some(NEEDED.iter().filter(|(bit, _)| bounding & (1 << bit) == 0).map(|(_, name)| *name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_what_root_lacks_for_criu() {
        assert_eq!(missing("CapBnd:\t000001ffffffffff\n"), Some(Vec::new()));
        assert_eq!(missing("CapEff:\t0\nCapBnd:\t000001fffeffffff\n"), Some(vec!["CAP_SYS_RESOURCE"]));
        assert_eq!(missing("Name:\txtask\n"), None);
    }
}
