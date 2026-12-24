//! Connecting a server over SSH, once (decision 0016): where to reach it, the key it was given, and what it
//! must be before anything is installed on it.

use std::time::Duration;

use crate::ids::{ServerId, TeamId};
use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TargetError {
    #[error("`{0}` is not a host name or IP address")]
    Host(String),
    #[error("`{0}` is not a user name a server would have")]
    User(String),
    #[error("`{0}` is not a port: 1 to 65535")]
    Port(String),
}

/// Where to reach a server over SSH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshTarget {
    pub host: String,
    pub user: String,
    pub port: u16,
}

impl SshTarget {
    /// `host` (a name or an IPv4 or IPv6 address), `user` (`root` when absent) and `port` (22 when absent).
    pub fn parse(host: &str, user: Option<&str>, port: Option<&str>) -> Result<Self, TargetError> {
        let host = host.trim().trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
        let host_ok = (1..=253).contains(&host.len())
            && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
            && !host.starts_with(['-', '.'])
            && !host.ends_with(['-', '.']);
        if !host_ok {
            return Err(TargetError::Host(host));
        }
        let user = user.map_or("root", str::trim).to_owned();
        let user_ok = (1..=32).contains(&user.len())
            && user.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            && user.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'));
        if !user_ok {
            return Err(TargetError::User(user));
        }
        let port = match port.map(str::trim) {
            None | Some("") => 22,
            Some(text) => {
                text.parse().ok().filter(|p| *p > 0).ok_or_else(|| TargetError::Port(text.to_owned()))?
            }
        };
        Ok(Self { host, user, port })
    }
}

/// The key Weft made to reach one server over SSH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionKey {
    /// The public half, in OpenSSH's form (`ssh-ed25519 AAAA… weft@srv_…`), for `authorized_keys`.
    pub public_key: String,
    /// The private half, sealed: it never leaves the control plane in the clear.
    pub sealed_key: Vec<u8>,
}

/// A server connected over SSH: where it is and the key made for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConnection {
    pub id: ServerId,
    /// The team that connected it: only its members may see it, fetch its install script or install on it.
    pub team: TeamId,
    pub target: SshTarget,
    /// The key Weft holds for it, rotated in place; `None` once revoked (decision 0070).
    pub key: Option<ConnectionKey>,
    /// The server's own key as Weft first saw it (`ssh-ed25519 AAAA…`), held to on every connection after.
    pub host_key: Option<String>,
    /// Whether its team wants the key kept, so that Weft never gives it up by itself (decision 0251).
    pub keep_key: bool,
    /// From which install on the key counts (decision 0251): 0 for the one made at the connect, and a new install stamp
    /// for one stored where none was held.
    pub key_mark: u64,
    pub created_at: Timestamp,
}

/// A server connected over SSH as its team is shown it: the public half of the key Weft holds, and not the sealed one,
/// nor the server's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownConnection {
    pub id: ServerId,
    pub target: SshTarget,
    /// `None` while Weft holds no key for it.
    pub public_key: Option<String>,
    pub keep_key: bool,
    pub created_at: Timestamp,
}

impl From<ServerConnection> for ShownConnection {
    fn from(connection: ServerConnection) -> Self {
        let ServerConnection { id, target, key, keep_key, created_at, .. } = connection;
        Self { id, target, public_key: key.map(|key| key.public_key), keep_key, created_at }
    }
}

/// How long an install over SSH counts as running that never said how it ended: past it, it counts as failed
/// (decision 0251).
pub const INSTALL_RUNS_AT_MOST: Duration = Duration::from_secs(12 * 60);

/// An install over SSH, as it is written down when it begins and when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SshInstall {
    pub stamp: u64,
    pub began_at: Timestamp,
    /// How it ended; `None` until it says.
    pub worked: Option<bool>,
}

impl SshInstall {
    fn running(&self, now: Timestamp) -> bool {
        self.worked.is_none() && now < self.began_at.plus(INSTALL_RUNS_AT_MOST)
    }
}

impl ServerConnection {
    /// Whether Weft may give its key up at `now` (`Due` in `specs/tla/SshKeyGivenUp.tla`), with `installs` written down
    /// for the server and its own key used since the install stamped `sealed`: a key is held that nobody said to keep,
    /// the agent of an install past its mark has called, no install runs, and the newest does not stand against it.
    pub fn key_due(&self, installs: &[SshInstall], sealed: u64, now: Timestamp) -> bool {
        let proven = installs.iter().max_by_key(|install| install.stamp).is_none_or(|newest| {
            sealed > newest.stamp || (sealed == newest.stamp && newest.worked == Some(true))
        });
        self.key.is_some()
            && !self.keep_key
            && sealed > self.key_mark
            && !installs.iter().any(|install| install.running(now))
            && proven
    }
}

/// What a server's processor is, as Weft's releases name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

impl Arch {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
        }
    }

    /// The kind `as_str` names; `None` for any other.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::X86_64, Self::Aarch64].into_iter().find(|arch| arch.as_str() == text)
    }
}

/// Whether two servers are known to differ in their processor's kind, so that a build made on one may not run on the
/// other: both have said theirs, and they are not the same (decision 0094).
pub fn known_to_differ(one: Option<Arch>, other: Option<Arch>) -> bool {
    one.zip(other).is_some_and(|(one, other)| one != other)
}

/// How the connecting user becomes root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootAccess {
    /// It is root.
    Root,
    /// Through `sudo` with no password.
    Sudo,
    /// Not at all, without a password nobody can type.
    No,
}

/// What a server said about itself before anything was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerFacts {
    /// `uname -m`.
    pub machine: String,
    /// `/etc/os-release`.
    pub os_release: String,
    pub systemd: bool,
    /// `systemctl --version`'s number, when it said one.
    pub systemd_version: Option<u32>,
    pub root: RootAccess,
    pub memory_kib: Option<u64>,
}

/// A server fit to install on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerCheck {
    pub arch: Arch,
    /// As the system names itself: `Ubuntu 24.04 LTS`.
    pub system: String,
    pub warnings: Vec<String>,
}

fn field<'a>(os_release: &'a str, key: &str) -> Option<&'a str> {
    os_release
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim().trim_matches('"'))
}

/// Whether `version` (`22.04`, `12`) is at least `major.minor`.
fn at_least(version: &str, major: u32, minor: u32) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let found = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    found >= (major, minor)
}

/// The oldest systemd that hands the agent's unit a cgroup of its own to give its apps limits in (decision 0078).
const SYSTEMD_AT_LEAST: u32 = 254;

/// Why the system named by `id` and `version` cannot run Weft, with what to do about it; none when it can
/// (decision 0091: Ubuntu 24.04 or Debian 13, or later).
fn system_problem(id: &str, version: &str, system: &str) -> Option<String> {
    const NEEDS: &str = "Weft needs Ubuntu 24.04 or later, or Debian 13 or later, to hold each app to its own \
                         limits and to run apps from a Dockerfile";
    match id {
        "ubuntu" if at_least(version, 24, 4) => None,
        "debian" if at_least(version, 13, 0) => None,
        "ubuntu" => Some(format!(
            "the system is {system}: {NEEDS}: upgrade it with `do-release-upgrade`, or reinstall it with Ubuntu 24.04"
        )),
        "debian" => Some(format!(
            "the system is {system}: {NEEDS}: upgrade it to Debian 13 (trixie) as Debian's release notes describe, \
             or reinstall it with Debian 13"
        )),
        _ => Some(format!(
            "the system is {system}: Weft supports Ubuntu 24.04 or later and Debian 13 or later first; reinstall \
             the server with one of them"
        )),
    }
}

/// The check before an install (decision 0016): every problem, each with exactly what to do about it.
pub fn check_server(facts: &ServerFacts) -> Result<ServerCheck, Vec<String>> {
    let mut problems = Vec::new();
    let arch = match facts.machine.trim() {
        "x86_64" | "amd64" => Some(Arch::X86_64),
        "aarch64" | "arm64" => Some(Arch::Aarch64),
        other => {
            problems.push(format!("the processor is {other}: Weft runs on x86-64 and arm64 servers"));
            None
        }
    };
    let id = field(&facts.os_release, "ID").unwrap_or("unknown");
    let version = field(&facts.os_release, "VERSION_ID").unwrap_or("");
    let system = field(&facts.os_release, "PRETTY_NAME").unwrap_or(id).to_owned();
    if let Some(problem) = system_problem(id, version, &system) {
        problems.push(problem);
    }
    if !facts.systemd {
        problems.push("systemd is not running: Weft's agent and router run as systemd services".to_owned());
    }
    if let Some(found) = facts.systemd_version.filter(|v| *v < SYSTEMD_AT_LEAST) {
        problems.push(format!(
            "systemd is {found}: Weft needs systemd {SYSTEMD_AT_LEAST} or later, which holds each app to its own \
             limits without root (Ubuntu 24.04 and Debian 13 have it); upgrade the system, or reinstall it with one of \
             them"
        ));
    }
    if facts.root == RootAccess::No {
        problems.push(
            "the user is not root and cannot use sudo without a password: connect as root, or allow it with a line \
             such as `deploy ALL=(ALL) NOPASSWD:ALL` in /etc/sudoers.d/weft"
                .to_owned(),
        );
    }
    let mut warnings = Vec::new();
    if facts.memory_kib.is_some_and(|kib| kib < 1024 * 1024) {
        warnings.push("the server has less than 1 GiB of memory: builds may run out of it".to_owned());
    }
    match arch {
        Some(arch) if problems.is_empty() => Ok(ServerCheck { arch, system, warnings }),
        _ => Err(problems),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(machine: &str, os_release: &str) -> ServerFacts {
        ServerFacts {
            machine: machine.to_owned(),
            os_release: os_release.to_owned(),
            systemd: true,
            systemd_version: Some(255),
            root: RootAccess::Root,
            memory_kib: Some(2 * 1024 * 1024),
        }
    }

    const UBUNTU: &str =
        "PRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n";

    #[test]
    fn servers_are_known_to_differ_only_when_both_said_their_kind_and_the_kinds_are_not_the_same() {
        let (x86, arm) = (Arch::parse("x86_64"), Arch::parse("aarch64"));
        assert_eq!((x86, arm, Arch::parse("riscv64")), (Some(Arch::X86_64), Some(Arch::Aarch64), None));
        assert!(!known_to_differ(x86, x86) && !known_to_differ(arm, arm), "the same");
        assert!(known_to_differ(x86, arm) && known_to_differ(arm, x86), "different");
        assert!(!known_to_differ(x86, None) && !known_to_differ(None, arm), "one not said");
        assert!(!known_to_differ(None, None), "neither said");
    }

    #[test]
    fn reads_a_target_as_ssh_would() {
        let target = SshTarget::parse(" Server.Example.com ", Some("deploy"), Some("2222")).unwrap();
        assert_eq!(
            (target.host.as_str(), target.user.as_str(), target.port),
            ("server.example.com", "deploy", 2222)
        );
        let defaults = SshTarget::parse("[2001:db8::1]", None, None).unwrap();
        assert_eq!(
            (defaults.host.as_str(), defaults.user.as_str(), defaults.port),
            ("2001:db8::1", "root", 22)
        );
        for (host, user, port) in [
            ("evil.example; rm -rf /", None, None),
            ("-oProxyCommand=x", None, None),
            ("a.example", Some("Root"), None),
            ("a.example", Some("x y"), None),
            ("a.example", None, Some("0")),
            ("a.example", None, Some("70000")),
        ] {
            assert!(SshTarget::parse(host, user, port).is_err(), "{host} {user:?} {port:?}");
        }
    }

    #[test]
    fn passes_a_supported_server() {
        let check = check_server(&facts("x86_64", UBUNTU)).unwrap();
        assert_eq!((check.arch, check.system.as_str()), (Arch::X86_64, "Ubuntu 24.04.1 LTS"));
        assert!(check.warnings.is_empty());
        let debian = "PRETTY_NAME=\"Debian GNU/Linux 13 (trixie)\"\nVERSION_ID=\"13\"\nID=debian\n";
        assert_eq!(check_server(&facts("aarch64", debian)).unwrap().arch, Arch::Aarch64);
        let later = "PRETTY_NAME=\"Ubuntu 26.04 LTS\"\nVERSION_ID=\"26.04\"\nID=ubuntu\n";
        assert!(check_server(&facts("x86_64", later)).is_ok());
        let mut unsaid = facts("x86_64", UBUNTU);
        unsaid.systemd_version = None;
        assert!(
            check_server(&unsaid).is_ok(),
            "a server that does not say its systemd is judged by its system"
        );
    }

    #[test]
    fn tells_an_older_ubuntu_or_debian_how_to_upgrade() {
        let jammy = "PRETTY_NAME=\"Ubuntu 22.04.5 LTS\"\nVERSION_ID=\"22.04\"\nID=ubuntu\n";
        let problems = check_server(&facts("x86_64", jammy)).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with("the system is Ubuntu 22.04.5 LTS: Weft needs Ubuntu 24.04 or later")
        );
        assert!(problems[0].contains("upgrade it with `do-release-upgrade`"), "{}", problems[0]);
        let bookworm = "PRETTY_NAME=\"Debian GNU/Linux 12 (bookworm)\"\nVERSION_ID=\"12\"\nID=debian\n";
        let problems = check_server(&facts("aarch64", bookworm)).unwrap_err();
        assert!(problems[0].contains("upgrade it to Debian 13 (trixie)"), "{problems:?}");
    }

    #[test]
    fn refuses_a_systemd_too_old_to_hold_apps_to_their_limits() {
        let mut old = facts("x86_64", UBUNTU);
        old.systemd_version = Some(252);
        let problems = check_server(&old).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with("systemd is 252: Weft needs systemd 254 or later"),
            "{}",
            problems[0]
        );
        old.systemd_version = Some(254);
        assert!(check_server(&old).is_ok());
    }

    #[test]
    fn names_every_problem_with_what_to_do() {
        let old = "PRETTY_NAME=\"Ubuntu 20.04.6 LTS\"\nVERSION_ID=\"20.04\"\nID=ubuntu\n";
        let mut bad = facts("armv7l", old);
        bad.systemd = false;
        bad.root = RootAccess::No;
        let problems = check_server(&bad).unwrap_err();
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems[1].contains("Ubuntu 20.04.6 LTS") && problems[1].contains("24.04 or later"));
        assert!(problems[3].contains("NOPASSWD"));
    }

    #[test]
    fn warns_of_little_memory_without_refusing() {
        let mut small = facts("x86_64", UBUNTU);
        small.memory_kib = Some(512 * 1024);
        assert_eq!(check_server(&small).unwrap().warnings.len(), 1);
    }
}
