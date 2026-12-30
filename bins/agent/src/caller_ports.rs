//! The caller ports (decision 0167): one on the server's loopback for each revision whose apps run here, which the
//! agent lists in `callers.json` for the router to listen on, and which the runtime forwards an app's calls to
//! `http://<project>.internal` to. The port is how the router knows which app called, since nothing an app sends can
//! say so; so a revision's processes are given it only once the router says, in `callers-held.json`, that it listens on
//! it for that revision. A port is taken back only once no process of its revision runs (a frozen app keeps its own),
//! and given again only once the router no longer listens on it (`specs/tla/CallerPorts.tla`). The ports a revision
//! reaches its services on are given beside it, by the same rules (`service_ports`).
//!
//! The names an app calls by are in `<data>/calls-hosts`, which the runtime shows each such app as its `/etc/hosts`:
//! the server's own, then `127.0.0.1 <project>.internal` for each of the team's projects and
//! `127.0.0.1 <service>.services.internal` for each of its services. It is written in place, never replaced, since a
//! container is shown the file it was started with, and goes on seeing it change.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use weft_adapter_runc::CALLS_HOSTS;
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPort, CallerPorts, ServiceCallerPort};
use weft_ports::ProcessCalls;

#[path = "service_ports.rs"]
pub(super) mod service_ports;

/// How long a revision's first process waits for the router to listen on its caller port before it starts without
/// one: the router looks four times a second.
const ROUTER_WAIT: Duration = Duration::from_secs(3);

/// The ports given.
#[derive(Clone, Default)]
struct Given {
    /// Each revision's own, for its calls.
    calls: BTreeMap<String, u16>,
    /// One for each revision and service.
    services: Vec<ServiceCallerPort>,
    /// How many commands of each revision run or are about to (`command_services`): kept in memory alone, since a
    /// command's way to the server ends with its agent.
    commands: BTreeMap<String, usize>,
}

impl Given {
    fn ports(&self) -> impl Iterator<Item = u16> {
        self.calls.values().copied().chain(self.services.iter().map(|given| given.port))
    }
}

/// The ports given, kept in `callers.json`, and what the hosts file last said.
pub(crate) struct Callers {
    data_dir: PathBuf,
    given: Mutex<Given>,
    named: Mutex<Option<String>>,
    router_wait: Duration,
    /// The router of a test, which has its turn before each look at what the router says.
    #[cfg(test)]
    router: Option<Box<dyn Fn() + Send + Sync>>,
}

impl Callers {
    /// The ports the agent before this one gave, which the router still listens on for the apps it left running.
    pub(crate) fn load(data_dir: &Path) -> std::io::Result<Self> {
        let listed: CallerPorts = super::left::parsed(&data_dir.join(CALLERS_FILE))?;
        let calls = listed.ports.into_iter().map(|given| (given.revision, given.port)).collect();
        let given = Given { calls, services: listed.services, commands: BTreeMap::new() };
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            given: Mutex::new(given),
            named: Mutex::default(),
            router_wait: ROUTER_WAIT,
            #[cfg(test)]
            router: None,
        })
    }

    /// Waits `within` for `router`, which answers from inside that wait, so that no test depends on how soon a thread of
    /// its own gets to. The one way to set the wait: a test says who answers in it, and `|| {}` never does.
    #[cfg(test)]
    pub(crate) fn with_router(&mut self, within: Duration, router: impl Fn() + Send + Sync + 'static) {
        self.router_wait = within;
        self.router = Some(Box::new(router));
    }

    fn given(&self) -> MutexGuard<'_, Given> {
        self.given.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every port given, which no app may be given to listen on.
    pub(crate) fn ports(&self) -> BTreeSet<u16> {
        self.given().ports().collect()
    }

    /// How `revision`'s processes call the team's other apps: its port, which `give` gives it if it has none (as
    /// `Callers::give` does), once the router listens on it for `revision`; and the hosts file. Why not, when the router
    /// does not listen in time.
    ///
    /// Something else may take the port between its giving and the router's listening (another program on the
    /// server), and then the router never can: a port the router does not hold in time and nothing leaves free is
    /// given up, once, for another, unless a process of `revision` `runs`: it goes on calling through the one it has. A
    /// free port the router has not taken means the router is not listening, which another port would not change.
    pub(crate) fn calls(
        &self,
        revision: &str,
        give: impl Fn() -> Result<u16, String>,
        runs: impl Fn() -> bool,
    ) -> Result<ProcessCalls, String> {
        let hosts = self.hosts()?;
        let mut port = give()?;
        let mut again = true;
        while !self.router_listens(revision, port) {
            if !std::mem::take(&mut again) || crate::app_ports::free(port) || runs() {
                return Err(format!(
                    "the router did not listen for its calls on port {port} within {}s",
                    self.router_wait.as_secs()
                ));
            }
            self.forget(revision, port)?;
            port = give()?;
        }
        Ok(ProcessCalls { port, hosts, services: Vec::new() })
    }

    /// Whether the router comes to say it listens on `port` for `revision` within the wait.
    fn router_listens(&self, revision: &str, port: u16) -> bool {
        self.router_says(|holds| {
            holds.ports.iter().any(|held| held.port == port && held.revision == revision)
        })
    }

    /// Whether what the router says it listens on comes to be as `wanted` within the wait.
    fn router_says(&self, wanted: impl Fn(&CallerPorts) -> bool) -> bool {
        let started = Instant::now();
        loop {
            #[cfg(test)]
            self.router.iter().for_each(|router| router());
            if wanted(&self.router_holds()) {
                return true;
            }
            if started.elapsed() >= self.router_wait {
                return false;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Takes back `revision`'s port while it is still `port`, so the next `give` chooses afresh.
    fn forget(&self, revision: &str, port: u16) -> Result<(), String> {
        let mut given = self.given();
        if given.calls.get(revision) != Some(&port) {
            return Ok(());
        }
        given.calls.remove(revision);
        self.list(&given)
    }

    /// `revision`'s port, given now if it has none, and listed for the router: never one of `taken`, another revision's,
    /// or one the router or anything else listens on.
    pub(crate) fn give(&self, revision: &str, taken: &BTreeSet<u16>) -> Result<u16, String> {
        let mut given = self.given();
        if let Some(port) = given.calls.get(revision) {
            return Ok(*port);
        }
        let port = self.pick(&given, taken)?;
        given.calls.insert(revision.to_owned(), port);
        if let Err(why) = self.list(&given) {
            given.calls.remove(revision);
            return Err(why);
        }
        Ok(port)
    }

    /// A port for a revision's calls or for one service of it: none of `taken` or `given`, nor one the router listens on.
    fn pick(&self, given: &Given, taken: &BTreeSet<u16>) -> Result<u16, String> {
        let held = self.router_holds();
        let mut avoid = taken.clone();
        avoid.extend(given.ports());
        avoid.extend(held.ports.iter().map(|held| held.port));
        avoid.extend(held.services.iter().map(|held| held.port));
        crate::app_ports::pick(&avoid)
    }

    /// Takes back the port of every revision `keep` says no to: one with no process left, which nothing forwards to.
    pub(crate) fn keep_only(&self, keep: impl Fn(&str) -> bool) -> Result<(), String> {
        let mut given = self.given();
        let before = given.calls.len();
        given.calls.retain(|revision, _| keep(revision));
        if given.calls.len() == before { Ok(()) } else { self.list(&given) }
    }

    /// Names `projects` and `services` in the hosts file, rewriting it in place when that changes what it says.
    pub(crate) fn name<'a>(
        &self,
        projects: impl IntoIterator<Item = &'a str>,
        services: impl IntoIterator<Item = &'a str>,
    ) -> Result<PathBuf, String> {
        let said = hosts_saying(projects, services);
        let mut named = self.named.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.data_dir.join(CALLS_HOSTS);
        if named.as_deref() != Some(said.as_str()) || !path.is_file() {
            write_in_place(&path, &said)?;
            *named = Some(said);
        }
        Ok(path)
    }

    /// The hosts file, as last named, or naming nothing of the team's yet.
    fn hosts(&self) -> Result<PathBuf, String> {
        let last = self.named.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let path = self.data_dir.join(CALLS_HOSTS);
        match last {
            Some(_) if path.is_file() => Ok(path),
            Some(said) => write_in_place(&path, &said).map(|()| path),
            None => self.name([], []),
        }
    }

    /// What the router says it listens on.
    fn router_holds(&self) -> CallerPorts {
        read(&self.data_dir.join(CALLERS_HELD_FILE)).unwrap_or_default()
    }

    /// Lists `given` for the router, whole, so it never reads half of it.
    fn list(&self, given: &Given) -> Result<(), String> {
        let ports =
            given.calls.iter().map(|(revision, port)| CallerPort { port: *port, revision: revision.clone() });
        let listed = CallerPorts { ports: ports.collect(), services: given.services.clone() };
        let temp = self.data_dir.join(format!(".{CALLERS_FILE}.tmp"));
        let written = serde_json::to_vec(&listed)
            .map_err(std::io::Error::other)
            .and_then(|json| std::fs::write(&temp, json))
            .and_then(|()| std::fs::rename(&temp, self.data_dir.join(CALLERS_FILE)));
        written.map_err(|e| format!("cannot write {CALLERS_FILE}: {e}"))
    }
}

fn read(path: &Path) -> Option<CallerPorts> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// The server's own `/etc/hosts`, then a line for each of `projects` and `services` whose name is a DNS label, as theirs
/// are.
fn hosts_saying<'a>(
    projects: impl IntoIterator<Item = &'a str>,
    services: impl IntoIterator<Item = &'a str>,
) -> String {
    let mut said =
        std::fs::read_to_string("/etc/hosts").unwrap_or_else(|_| "127.0.0.1 localhost\n".to_owned());
    if !said.is_empty() && !said.ends_with('\n') {
        said.push('\n');
    }
    said.push_str("# The team's apps, each called as http://<project>.internal (Weft, decision 0167)\n");
    let names: BTreeSet<&str> = projects.into_iter().filter(|name| label(name)).collect();
    for name in names {
        said.push_str(&format!("127.0.0.1 {name}.internal\n"));
    }
    let names: BTreeSet<&str> = services.into_iter().filter(|name| label(name)).collect();
    if !names.is_empty() {
        said.push_str(
            "# The team's services, which only an app that is linked to one reaches (Weft, decision 2051)\n",
        );
    }
    for name in names {
        said.push_str(&format!("127.0.0.1 {name}.services.internal\n"));
    }
    said
}

/// Whether `name` is a DNS label: lowercase letters, digits and inner hyphens, at most 63 of them.
fn label(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// Writes `said` over the file at `path` in place, so a container shown it sees the change; made, readable by all,
/// where there is none. Anything but a file there (a link, say) goes first.
fn write_in_place(path: &Path, said: &str) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let shown = path.display();
    if std::fs::symlink_metadata(path).is_ok_and(|found| !found.is_file()) {
        weft_folders::remove(path).map_err(|e| format!("{shown}: {e}"))?;
    }
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o644)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .and_then(|mut file| {
            file.set_permissions(std::fs::Permissions::from_mode(0o644))?;
            file.write_all(said.as_bytes())?;
            file.set_len(u64::try_from(said.len()).map_err(std::io::Error::other)?)
        });
    written.map_err(|e| format!("cannot write {shown}: {e}"))
}

#[cfg(test)]
#[path = "caller_ports_tests.rs"]
mod tests;
