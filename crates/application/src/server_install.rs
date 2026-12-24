//! Installing Weft on a connected server over SSH (decision 0016): ask the server what it is, check that,
//! and only then run the install script as root. The first connection pins the server's own key; every
//! later one is held to it. An install is written down as begun before it first signs in, and how it ended after it
//! last did, so Weft knows when it still needs its key (decision 0251; `specs/tla/SshKeyGivenUp.tla`).

use std::time::Duration;

use weft_domain::{RootAccess, ServerCheck, ServerConnection, ServerFacts, ServerId, TeamId, check_server};
use weft_ports::{
    Clock, Credential, InstallBegun, KeyEdit, MOST_SAID, MessageAuth, Remote, RemoteError, RemoteShell,
    Sealer, ServerStore, SshInstallStore,
};

use crate::connect::{ConnectError, ssh_key_context};
use crate::install::{InstallSettings, UnsafeSetting, install_script};
use crate::logs::redact_cut;
use crate::server_keys::ServerKeys;

/// What the server is asked first: its processor, its system, systemd and its version, root, and memory.
/// Read-only, and the same on every server.
pub const FACTS_COMMAND: &str = "uname -m; echo '--- os-release'; cat /etc/os-release 2>/dev/null; \
echo '--- weft'; if [ -d /run/systemd/system ]; then echo systemd=yes; else echo systemd=no; fi; \
systemctl --version 2>/dev/null | head -n 1; \
if [ \"$(id -u)\" = 0 ]; then echo root=root; elif sudo -n true 2>/dev/null; then echo root=sudo; \
else echo root=no; fi; grep -m1 '^MemTotal:' /proc/meminfo";

/// What runs Weft's install script, handed it on standard input: as root, or through sudo for a user who may use it.
pub const INSTALL_COMMAND: &str = "bash -s 2>&1";
pub const INSTALL_WITH_SUDO: &str = "sudo -n bash -s 2>&1";

const FACTS_LIMIT: Duration = Duration::from_secs(30);
/// Long enough for the archive's indexes, fetched again for up to two minutes while a mirror syncs, and two downloads
/// on a slow line.
const INSTALL_LIMIT: Duration = Duration::from_secs(600);

/// The most of an install cut short that is shown: its last lines, and no more than these bytes of them.
const SHOWN_LINES: usize = 200;
const SHOWN_BYTES: usize = 64 * 1024;

/// The end of what an install cut short had `said`, for a person to read, without the install `key` its script carries.
fn end_of_log(said: &[u8], key: &str) -> String {
    let told = redact_cut(&String::from_utf8_lossy(said), key);
    let told = told.trim_end();
    let line = told.rmatch_indices('\n').nth(SHOWN_LINES - 1).map_or(0, |(at, _)| at + 1);
    let byte = told.ceil_char_boundary(told.len().saturating_sub(SHOWN_BYTES));
    told.get(line.max(byte)..).unwrap_or_default().to_owned()
}

/// What `FACTS_COMMAND` printed, read back.
pub fn read_facts(printed: &str) -> ServerFacts {
    let (machine, rest) = printed.split_once("--- os-release").unwrap_or((printed, ""));
    let (os_release, ours) = rest.split_once("--- weft").unwrap_or((rest, ""));
    let value = |key: &str| ours.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='));
    let root = match value("root") {
        Some("root") => RootAccess::Root,
        Some("sudo") => RootAccess::Sudo,
        _ => RootAccess::No,
    };
    let memory_kib = ours
        .lines()
        .find_map(|line| line.trim().strip_prefix("MemTotal:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok());
    // `systemd 255 (255.4-1ubuntu8)`.
    let systemd_version = ours
        .lines()
        .find_map(|line| line.trim().strip_prefix("systemd "))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok());
    ServerFacts {
        machine: machine.trim().to_owned(),
        os_release: os_release.trim().to_owned(),
        systemd: value("systemd") == Some("yes"),
        systemd_version,
        root,
        memory_kib,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallError {
    #[error(transparent)]
    Connect(#[from] ConnectError),
    #[error("{0}")]
    Remote(#[from] RemoteError),
    /// The check found what has to change on the server first; nothing was installed.
    #[error("this server cannot run Weft yet:\n{}", .0.iter().map(|p| format!("- {p}")).collect::<Vec<_>>().join("\n"))]
    Unfit(Vec<String>),
    #[error("the install script stopped (exit status {}):\n{log}", status.map_or_else(|| "none".to_owned(), |s| s.to_string()))]
    ScriptFailed { status: Option<u32>, log: String },
    /// Weft stopped waiting for the script, which a server can go on running: `log` is the end of what it had said by
    /// then, so how far it got.
    #[error(
        "the install script was still running after {seconds} seconds, so Weft stopped waiting for it (it may still be running on the server); it had said:\n{log}"
    )]
    TimedOut { seconds: u64, log: String },
    /// Weft stopped listening to the script, which a server can go on running: `log` is the end of what was kept of it.
    #[error(
        "the install script said more than {MOST_SAID} bytes, so Weft stopped listening to it (it may still be running on the server); the last Weft heard was:\n{log}"
    )]
    SaidTooMuch { log: String },
    #[error(transparent)]
    Unsafe(#[from] UnsafeSetting),
    #[error("the server's key does not open: it was sealed under another WEFT_SECRET_KEY")]
    KeyDoesNotOpen,
    /// Its key was revoked (decision 0070): a new one has to be made and added first.
    #[error(
        "Weft holds no SSH key for {0} since it was revoked: `weft servers rotate-key {0}` makes one to add"
    )]
    NoKey(ServerId),
    /// The key was rotated between the moment the install read it and the moment it began.
    #[error(
        "the SSH key Weft holds for {0} was changed as this install began, so nothing was sent to the server: try again"
    )]
    KeyChanged(ServerId),
}

/// An install that finished: what the server is, and what the script said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub server: ServerId,
    pub check: ServerCheck,
    pub log: String,
    /// Whether Weft keeps its key to the server, as this install or the team before it said (decision 0251).
    pub keeps_key: bool,
}

/// Where the agent will call, for which team, and which release to install: everything the script needs but
/// the server, whose install key it signs (decisions 0041, 0180).
#[derive(Clone, Copy)]
pub struct Release<'a> {
    pub control_plane: &'a str,
    /// Signs each server's key.
    pub keys: &'a dyn MessageAuth,
    /// The team the servers are installed for.
    pub team: &'a TeamId,
    pub releases: &'a str,
    pub version: &'a str,
    /// Weft's public key as the control plane was built with it, which the release must be signed with (decision
    /// 0189); none for a control plane built without it.
    pub release_key: Option<&'a str>,
    /// When the install is made: the control plane's clock in milliseconds, later for each install of a server, so a
    /// new install's key works though its own key has spent the one before.
    pub stamp: u64,
}

/// What an install says when the control plane has no release key to check with: shown to whoever asked for the install,
/// not only in the script's own log, since what it did not check now runs as root on their server.
pub const UNSIGNED: &str = "Weft's signature on this release was not checked: the control plane was built without \
Weft's release key (WEFT_RELEASE_PUBLIC_KEY), so the release was checked only against sums from the place it came from \
(decision 0189)";

impl std::fmt::Debug for Release<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Release")
            .field("control_plane", &self.control_plane)
            .field("team", &self.team)
            .field("version", &self.version)
            .field("release_key", &self.release_key)
            .field("stamp", &self.stamp)
            .finish_non_exhaustive()
    }
}

impl Release<'_> {
    /// The script that installs this release on `server`, a server a person connected, with an install key in it:
    /// the control plane answers it with the server's own key, and takes it no more once that is used.
    pub fn script_for(&self, server: &ServerId) -> Result<String, UnsafeSetting> {
        self.script(server, false)
    }

    /// The script a server Weft creates in the team's cloud runs on its first boot: this release, and the server
    /// locked down (decision 0108).
    pub fn cloud_script_for(&self, server: &ServerId) -> Result<String, UnsafeSetting> {
        self.script(server, true)
    }

    /// The install key `server`'s script carries: the same one each time this release is asked.
    fn install_key(&self, server: &ServerId) -> String {
        ServerKeys { auth: self.keys }.issue_install(self.team, server, self.stamp)
    }

    fn script(&self, server: &ServerId, locked_down: bool) -> Result<String, UnsafeSetting> {
        let key = self.install_key(server);
        install_script(&InstallSettings {
            server,
            control_plane: self.control_plane,
            agent_token: &key,
            releases: self.releases,
            version: self.version,
            release_key: self.release_key,
            locked_down,
        })
    }
}

/// A release for tests: every server's install key signed under a test secret, for the first team.
#[cfg(test)]
pub(crate) fn test_release() -> Release<'static> {
    static KEYS: std::sync::LazyLock<weft_adapter_fakes::TestMessageAuth> =
        std::sync::LazyLock::new(|| weft_adapter_fakes::TestMessageAuth::new("server keys"));
    static TEAM: std::sync::LazyLock<TeamId> = std::sync::LazyLock::new(TeamId::first);
    Release {
        control_plane: "https://cp.example.com",
        keys: &*KEYS,
        team: &TEAM,
        releases: "https://github.com/weftsh/weft/releases/download",
        version: "0.1.0",
        // RFC 8032's first test key: a release in these tests is checked against it.
        release_key: Some("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"),
        stamp: 1,
    }
}

#[derive(Debug)]
pub struct Install<'a, S, I, X: ?Sized, R: ?Sized, C: ?Sized> {
    pub store: &'a S,
    /// Where each install is written down as it begins and as it ends.
    pub installs: &'a I,
    pub sealer: &'a X,
    pub shell: &'a R,
    pub clock: &'a C,
}

impl<S, I, X, R, C> Install<'_, S, I, X, R, C>
where
    S: ServerStore,
    I: SshInstallStore,
    X: Sealer + ?Sized,
    R: RemoteShell + ?Sized,
    C: Clock + ?Sized,
{
    /// Checks the server `id`, one the release's team connected, and, if it can run Weft, installs the agent
    /// and router on it. Another team's connection is not found. With a one-time `password`, Weft first signs in
    /// with it to add its own key (decision 0070), and uses the key from then on; the password is not kept.
    /// `keep_key` says that the team wants Weft's key kept, which counts from the beginning of the install, however it
    /// ends (decision 0251); without it, what the team said before stands.
    ///
    /// Nothing is sent to the server unless the install is written down as begun, with the key it read still held.
    pub async fn install(
        &self,
        id: &str,
        release: &Release<'_>,
        password: Option<&str>,
        keep_key: bool,
    ) -> Result<Installed, InstallError> {
        let server = ServerId::parse(id).map_err(|_| ConnectError::NotFound(id.to_owned()))?;
        let connection = self
            .store
            .connection(release.team, &server)
            .await
            .map_err(ConnectError::from)?
            .ok_or_else(|| ConnectError::NotFound(id.to_owned()))?;
        let script = release.script_for(&server)?;
        let key = connection.key.as_ref().ok_or_else(|| InstallError::NoKey(server.clone()))?;
        let private = self
            .sealer
            .open(&key.sealed_key, &ssh_key_context(&server))
            .map_err(|_| InstallError::KeyDoesNotOpen)?;
        self.begin(&connection, &key.public_key, release, keep_key).await?;
        let ended = self.run(&connection, (&key.public_key, &private), release, &script, password).await;
        let worked = ended.is_ok();
        if let Err(error) = self.installs.end_install(&server, release.stamp, worked).await {
            tracing::warn!(
                %server, stamp = release.stamp, worked, %error,
                "how an install over SSH ended was not written down: it counts as failed 12 minutes after it began"
            );
        }
        let (check, log) = ended?;
        Ok(Installed { server, check, log, keeps_key: keep_key || connection.keep_key })
    }

    /// Writes the install down as begun, if the server's key is still `public_key`, which it read.
    async fn begin(
        &self,
        connection: &ServerConnection,
        public_key: &str,
        release: &Release<'_>,
        keep_key: bool,
    ) -> Result<(), InstallError> {
        let server = &connection.id;
        let at = self.clock.now();
        let install = InstallBegun { server, stamp: release.stamp, public_key, keep_key, at };
        if self.installs.begin_install(install).await.map_err(ConnectError::from)? {
            return Ok(());
        }
        let now = self.store.connection(release.team, server).await.map_err(ConnectError::from)?;
        let now = now.ok_or_else(|| ConnectError::NotFound(server.to_string()))?;
        Err(match now.key {
            Some(_) => InstallError::KeyChanged(server.clone()),
            None => InstallError::NoKey(server.clone()),
        })
    }

    /// Every sign-in of an install that has begun: with the `password`, if one is given, to add the key, and then with
    /// the key, of which `public` and `private` are the halves, to check the server and to run the `script`. What the
    /// server is, and what the script said.
    async fn run(
        &self,
        connection: &ServerConnection,
        (public, private): (&str, &str),
        release: &Release<'_>,
        script: &str,
        password: Option<&str>,
    ) -> Result<(ServerCheck, String), InstallError> {
        let server = &connection.id;
        let mut host_key = connection.host_key.clone();
        if let Some(password) = password {
            let credential = Credential::Password(password);
            let once = Remote { target: &connection.target, credential, host_key: host_key.as_deref() };
            let seen = self.shell.edit_keys(&once, KeyEdit::Add(public), FACTS_LIMIT).await?;
            host_key.get_or_insert(seen);
        }
        let remote = Remote {
            target: &connection.target,
            credential: Credential::Key(private),
            host_key: host_key.as_deref(),
        };
        let asked = self.shell.run(&remote, FACTS_COMMAND, b"", FACTS_LIMIT).await?;
        if connection.host_key.is_none() {
            self.store.pin_host_key(server, &asked.host_key).await.map_err(ConnectError::from)?;
        }
        let facts = read_facts(&String::from_utf8_lossy(&asked.stdout));
        let mut check = check_server(&facts).map_err(InstallError::Unfit)?;
        if release.release_key.is_none() {
            check.warnings.push(UNSIGNED.to_owned());
        }
        let pinned = Remote { host_key: Some(&asked.host_key), ..remote };
        let command = match facts.root {
            RootAccess::Sudo => INSTALL_WITH_SUDO,
            RootAccess::Root | RootAccess::No => INSTALL_COMMAND,
        };
        let install_key = release.install_key(server);
        let ran = match self.shell.run(&pinned, command, script.as_bytes(), INSTALL_LIMIT).await {
            Err(RemoteError::TimedOut { seconds, said }) => {
                return Err(InstallError::TimedOut { seconds, log: end_of_log(&said, &install_key) });
            }
            Err(RemoteError::SaidTooMuch { said }) => {
                return Err(InstallError::SaidTooMuch { log: end_of_log(&said, &install_key) });
            }
            ran => ran?,
        };
        let mut log = String::from_utf8_lossy(&ran.stdout).into_owned();
        log.push_str(&String::from_utf8_lossy(&ran.stderr));
        let log = redact_cut(&log, &install_key);
        if ran.status != Some(0) {
            return Err(InstallError::ScriptFailed { status: ran.status, log });
        }
        Ok((check, log))
    }
}

#[cfg(test)]
#[path = "server_install_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "server_install_written_tests.rs"]
mod written_tests;
