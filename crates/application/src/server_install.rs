//! Installing Weft on a connected server over SSH (decision 0016): ask the server what it is, check that,
//! and only then run the install script as root. The first connection pins the server's own key; every
//! later one is held to it.

use std::time::Duration;

use weft_domain::{RootAccess, ServerCheck, ServerFacts, ServerId, check_server};
use weft_ports::{Remote, RemoteError, RemoteShell, Sealer, ServerStore};

use crate::connect::{ConnectError, ssh_key_context};
use crate::install::{InstallSettings, UnsafeSetting, install_script};

/// What the server is asked first: its processor, its system, systemd, root, and memory. Read-only, and
/// the same on every server.
pub const FACTS_COMMAND: &str = "uname -m; echo '--- os-release'; cat /etc/os-release 2>/dev/null; \
echo '--- weft'; if [ -d /run/systemd/system ]; then echo systemd=yes; else echo systemd=no; fi; \
if [ \"$(id -u)\" = 0 ]; then echo root=root; elif sudo -n true 2>/dev/null; then echo root=sudo; \
else echo root=no; fi; grep -m1 '^MemTotal:' /proc/meminfo";

const FACTS_LIMIT: Duration = Duration::from_secs(30);
/// Long enough for `apt-get update` and two downloads on a slow line.
const INSTALL_LIMIT: Duration = Duration::from_secs(600);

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
    ServerFacts {
        machine: machine.trim().to_owned(),
        os_release: os_release.trim().to_owned(),
        systemd: value("systemd") == Some("yes"),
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
    #[error(transparent)]
    Unsafe(#[from] UnsafeSetting),
    #[error("the server's key does not open: it was sealed under another WEFT_SECRET_KEY")]
    KeyDoesNotOpen,
}

/// An install that finished: what the server is, and what the script said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub server: ServerId,
    pub check: ServerCheck,
    pub log: String,
}

/// Where the agent will call, and which release to install: everything the script needs but the server.
#[derive(Debug, Clone, Copy)]
pub struct Release<'a> {
    pub control_plane: &'a str,
    pub agent_token: &'a str,
    pub releases: &'a str,
    pub version: &'a str,
}

#[derive(Debug)]
pub struct Install<'a, S, X: ?Sized, R: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub shell: &'a R,
}

impl<S: ServerStore, X: Sealer + ?Sized, R: RemoteShell + ?Sized> Install<'_, S, X, R> {
    /// Checks the server `id` and, if it can run Weft, installs the agent and router on it.
    pub async fn install(&self, id: &str, release: &Release<'_>) -> Result<Installed, InstallError> {
        let server = ServerId::parse(id).map_err(|_| ConnectError::NotFound(id.to_owned()))?;
        let connection = self
            .store
            .connection(&server)
            .await
            .map_err(ConnectError::from)?
            .ok_or_else(|| ConnectError::NotFound(id.to_owned()))?;
        let settings = InstallSettings {
            server: &server,
            control_plane: release.control_plane,
            agent_token: release.agent_token,
            releases: release.releases,
            version: release.version,
        };
        let script = install_script(&settings)?;
        let private = self
            .sealer
            .open(&connection.sealed_key, &ssh_key_context(&server))
            .map_err(|_| InstallError::KeyDoesNotOpen)?;
        let remote = Remote {
            target: &connection.target,
            private_key: &private,
            host_key: connection.host_key.as_deref(),
        };
        let asked = self.shell.run(&remote, FACTS_COMMAND, b"", FACTS_LIMIT).await?;
        if connection.host_key.is_none() {
            self.store.pin_host_key(&server, &asked.host_key).await.map_err(ConnectError::from)?;
        }
        let facts = read_facts(&String::from_utf8_lossy(&asked.stdout));
        let check = check_server(&facts).map_err(InstallError::Unfit)?;
        let pinned = Remote { host_key: Some(&asked.host_key), ..remote };
        let command = match facts.root {
            RootAccess::Sudo => "sudo -n bash -s 2>&1",
            RootAccess::Root | RootAccess::No => "bash -s 2>&1",
        };
        let ran = self.shell.run(&pinned, command, script.as_bytes(), INSTALL_LIMIT).await?;
        let mut log = String::from_utf8_lossy(&ran.stdout).into_owned();
        log.push_str(&String::from_utf8_lossy(&ran.stderr));
        if ran.status != Some(0) {
            return Err(InstallError::ScriptFailed { status: ran.status, log });
        }
        Ok(Installed { server, check, log })
    }
}

#[cfg(test)]
#[path = "server_install_tests.rs"]
mod tests;
