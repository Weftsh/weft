//! The tests of `weft-adapter-runc` make real containers, with cgroups, so they run as root: as they are when
//! the gates run as root, and under `sudo -n` when they do not (GitHub's runners, which allow it). A laptop
//! with neither, or without runc or pasta (which joins an image app's network to the server's), leaves that
//! crate out, loudly; CI fails. Its snapshot tests need CRIU too, and
//! the capabilities CRIU needs to save another user's process: a machine without them leaves those tests out,
//! loudly (this cloud sandbox, whose root lacks `CAP_SYS_RESOURCE`); CI installs CRIU and fails without it. Its
//! tests of the cgroup systemd hands an agent that is not root need systemd 254 or later on cgroup v2: a machine
//! without (this cloud sandbox again) leaves them out, loudly; CI's runners have it, and CI fails without. Its
//! tests of containers gVisor makes (decision 0107) need runsc: a machine without leaves them out, loudly; CI
//! installs it and fails without.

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
        return Ok(AsRoot::Under(SUDO));
    }
    Err("they make containers, which takes root or sudo without a password".to_owned())
}

/// What the container tests run under where the gates are not root. sudo-rs, Ubuntu's sudo from 25.10 and so
/// GitHub's runners' from 26.04, ignores `-E` from its 0.2.8 and starts the command with a reset environment, so
/// each variable the tests need as root is named: `LLVM_PROFILE_FILE`, where cargo-llvm-cov has them write their
/// counts. Without it, root's counts went to a file the report never reads, and `weft-adapter-runc` read 0.00%.
pub(crate) const SUDO: &str = "sudo -n --preserve-env=LLVM_PROFILE_FILE";

/// The variable cargo reads a test runner from for this machine's own target (`rustc -vV`'s host).
pub(crate) fn runner_variable() -> Result<String, String> {
    let output = Command::new("rustc").arg("-vV").output().map_err(|e| format!("cannot run rustc: {e}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let host = text.lines().find_map(|line| line.strip_prefix("host: ")).ok_or("rustc names no host")?;
    Ok(format!("CARGO_TARGET_{}_RUNNER", host.trim().to_uppercase().replace(['-', '.'], "_")))
}

/// Its snapshot tests, by the module they are in, as nextest and libtest name them.
const SNAPSHOT_TESTS: &str = "snapshot::with_criu::";

/// Its tests of the cgroup systemd hands an agent that is not root (decision 0078), by the module they are in.
const DELEGATION_TESTS: &str = "delegation::on_systemd::";

/// Its tests of containers gVisor's runsc makes (decision 0107), by the module they are in.
const GVISOR_TESTS: &str = "with_runsc::";

/// Whether this machine has something, or what is missing.
pub(crate) type Can = fn() -> Result<(), String>;

/// Its tests that need more than runc and root: the module they are in, what they are, and whether they run here.
pub(crate) const NEEDING_MORE: [(&str, &str, Can); 3] = [
    (SNAPSHOT_TESTS, "snapshot tests", snapshots),
    (DELEGATION_TESTS, "tests of cgroups systemd hands the agent", delegation),
    (GVISOR_TESTS, "tests under gVisor", gvisor),
];

/// Whether gVisor's runsc is installed here, for its tests.
fn gvisor() -> Result<(), String> {
    if has_tool("runsc", &["--version"]) { Ok(()) } else { Err("gVisor's runsc is not installed".to_owned()) }
}

/// The systemd that hands a unit's processes a subgroup of its cgroup (`DelegateSubgroup=`), as the agent's asks.
const DELEGATING_SYSTEMD: u32 = 254;

/// Whether systemd here hands a unit its cgroup as the install's agent unit asks: systemd 254 or later running the
/// machine, on cgroup v2 with the controllers containers are held by.
fn delegation() -> Result<(), String> {
    let init = std::fs::read_to_string("/proc/1/comm").unwrap_or_default();
    if init.trim() != "systemd" {
        return Err("systemd is not running this machine".to_owned());
    }
    let controllers = std::fs::read_to_string("/sys/fs/cgroup/cgroup.controllers")
        .map_err(|_| "its cgroups are not cgroup v2".to_owned())?;
    for wanted in ["cpu", "memory", "pids"] {
        if !controllers.split_whitespace().any(|c| c == wanted) {
            return Err(format!("its cgroup v2 has no {wanted} controller"));
        }
    }
    let said =
        Command::new("systemctl").arg("--version").output().map_err(|e| format!("no systemctl: {e}"))?;
    match systemd_version(&String::from_utf8_lossy(&said.stdout)) {
        Some(version) if version >= DELEGATING_SYSTEMD => Ok(()),
        Some(version) => Err(format!("systemd {version} is older than {DELEGATING_SYSTEMD}")),
        None => Err("systemctl names no version".to_owned()),
    }
}

/// The version on `systemctl --version`'s first line (`systemd 255 (255.4-1ubuntu8)`).
fn systemd_version(said: &str) -> Option<u32> {
    said.lines().next()?.strip_prefix("systemd ")?.split_whitespace().next()?.parse().ok()
}

/// The capabilities CRIU needs to save another user's process, by their bit (`linux/capability.h`), as the
/// adapter checks them.
const NEEDED: [(u32, &str); 4] =
    [(12, "CAP_NET_ADMIN"), (19, "CAP_SYS_PTRACE"), (21, "CAP_SYS_ADMIN"), (24, "CAP_SYS_RESOURCE")];

/// Whether CRIU can snapshot containers here: installed, and the capabilities it needs within root's reach
/// (the bounding set, which root under sudo has too).
fn snapshots() -> Result<(), String> {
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

    /// Run through sudo for real wherever it asks for no password, as on CI's runners, whose sudo is sudo-rs.
    #[test]
    fn hands_the_tests_it_runs_as_root_where_to_write_their_counts() {
        if !has_tool("sudo", &["-n", "true"]) {
            assert!(std::env::var_os("CI").is_none(), "CI's runners have sudo without a password");
            eprintln!("  LEFT OUT: sudo asks for a password here");
            return;
        }
        let file = "/tmp/weft-%p-%4m.profraw";
        let mut words = SUDO.split_whitespace();
        let said = Command::new(words.next().unwrap())
            .args(words)
            .args(["printenv", "LLVM_PROFILE_FILE"])
            .env("LLVM_PROFILE_FILE", file)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&said.stdout).trim(),
            file,
            "{}",
            String::from_utf8_lossy(&said.stderr)
        );
    }

    #[test]
    fn reads_systemds_version() {
        assert_eq!(systemd_version("systemd 255 (255.4-1ubuntu8)\n+PAM +AUDIT\n"), Some(255));
        assert_eq!(systemd_version("systemd 249 (249.11-0ubuntu3.12)\n"), Some(249));
        assert_eq!(systemd_version("not systemd\n"), None);
    }

    #[test]
    fn names_what_root_lacks_for_criu() {
        assert_eq!(missing("CapBnd:\t000001ffffffffff\n"), Some(Vec::new()));
        assert_eq!(missing("CapEff:\t0\nCapBnd:\t000001fffeffffff\n"), Some(vec!["CAP_SYS_RESOURCE"]));
        assert_eq!(missing("Name:\txtask\n"), None);
    }
}
