//! The OCI runtime's command line, runc's or gVisor's runsc (decision 0107), each call keeping what it knows of its
//! containers in a `state` folder of its own.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use weft_os::output_within;

/// How long a call that answers at once may take, whatever the server is busy with: its version, its containers, a
/// signal, new limits.
pub(crate) const QUICK: Duration = Duration::from_secs(60);
/// How long one that makes, saves or restores a container may: an app that holds a lot of memory takes minutes to save.
/// Under what the agent waits for the runtime service, which then still says what took too long.
pub(crate) const MAKING: Duration = Duration::from_secs(540);

/// What a server's containers are made with (decision 0107).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Engine {
    /// runc: each container shares the server's kernel, held apart by its namespaces.
    #[default]
    Runc,
    /// gVisor's runsc: each container is given a kernel of its own in user space, which uses the network made for
    /// the container as its own, so a way into the server's kernel has to get through gVisor's first. On `platform`
    /// (`systrap`, `ptrace`, `kvm`) or runsc's own default.
    Gvisor { platform: Option<String> },
}

impl Engine {
    /// The program that makes its containers.
    pub fn program(&self) -> &'static str {
        match self {
            Self::Runc => "runc",
            Self::Gvisor { .. } => "runsc",
        }
    }

    /// How a person reads it: `runc`, or `gVisor` with its platform.
    pub fn describe(&self) -> String {
        match self {
            Self::Runc => "runc".to_owned(),
            Self::Gvisor { platform: None } => "gVisor (runsc)".to_owned(),
            Self::Gvisor { platform: Some(platform) } => {
                format!("gVisor (runsc, on its {platform} platform)")
            }
        }
    }

    pub fn gvisor(&self) -> bool {
        matches!(self, Self::Gvisor { .. })
    }
}

/// Whether `engine` can be run here, and `cgroups` (`/weft`) is a cgroup path a container's own can be made under.
pub(crate) fn usable(engine: &Engine, cgroups: &str) -> std::io::Result<()> {
    let program = engine.program();
    let version = output_within(Command::new(program).arg("--version"), QUICK);
    if !version.is_ok_and(|output| output.status.success()) {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("{program} is not installed")));
    }
    if !cgroups.starts_with('/') || cgroups.contains("..") {
        return Err(std::io::Error::other(format!("`{cgroups}` is not a cgroup path")));
    }
    Ok(())
}

/// One runtime's way of calling its engine: which, and where it keeps what the engine knows of its containers.
#[derive(Debug, Clone)]
pub(crate) struct Oci {
    pub(crate) engine: Engine,
    pub(crate) state: PathBuf,
    /// The agent is not root. runc is given a user namespace in each config; runsc's `run` is told (`to_run`), and
    /// runs where it is started, inside pasta's namespaces (`isolation::entering`).
    pub(crate) rootless: bool,
}

impl Oci {
    /// Its program and the flags every call to it takes, before the subcommand.
    pub(crate) fn words(&self) -> Vec<OsString> {
        let mut words = vec![self.engine.program().into(), "--root".into(), self.state.clone().into()];
        if let Engine::Gvisor { platform } = &self.engine {
            // gVisor's kernel uses the network it is started in as its own, the one pasta made for the container
            // (`isolation`), as runc's containers join theirs: the router reaches each app at the port forwarded in.
            words.push("--network=host".into());
            if let Some(platform) = platform {
                words.push(format!("--platform={platform}").into());
            }
            // In tests, what runsc itself says goes beside its state, for a test that fails to say why.
            #[cfg(test)]
            words.extend([
                "--debug".into(),
                format!("--debug-log={}/", tests::debug_log(&self.state).display()).into(),
            ]);
        }
        words
    }

    /// Its words for `run`. runsc whose agent is not root is told so: it then makes no cgroup for the container
    /// (`makes_no_cgroup`), which the shell that starts it makes, holds to its limits and enters first
    /// (`limits::entered`). It is started inside pasta's namespaces, where it holds every capability it needs and makes
    /// no user namespace of its own. Every other call is made outside them, as the agent's user, which needs no
    /// capability: told it is rootless there, runsc would make a user namespace to get them, which Ubuntu (from 24.04)
    /// makes without capabilities.
    pub(crate) fn to_run(&self) -> Vec<OsString> {
        let mut words = self.words();
        if self.makes_no_cgroup() {
            words.push("--rootless".into());
        }
        words
    }

    /// Whether its `run` leaves the container's cgroup to whoever starts it: runsc run rootless, which reads none of
    /// the config's.
    pub(crate) fn makes_no_cgroup(&self) -> bool {
        self.rootless && self.engine.gvisor()
    }

    /// A call to it, ready for its subcommand.
    pub(crate) fn command(&self) -> Command {
        let words = self.words();
        let (program, flags) =
            words.split_first().map_or((OsString::new(), &[][..]), |(p, f)| (p.clone(), f));
        let mut command = Command::new(program);
        command.args(flags).stdin(Stdio::null());
        command
    }

    /// Runs it, answering what it printed, or what it said went wrong.
    pub(crate) fn call(&self, args: &[&str]) -> Result<String, String> {
        let program = self.engine.program();
        let output = output_within(self.command().args(args), QUICK)
            .map_err(|e| format!("cannot run {program}: {e}"))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }

    /// `list` as a runtime starts, asked again a few times: nothing is made until what runs already is known.
    pub(crate) fn list_at_start(&self) -> Result<BTreeMap<String, String>, String> {
        let mut listed = self.list();
        // ast-grep-ignore: test-wait-counted-in-looks -- no test: how often `list` is asked again.
        for _ in 0..4 {
            if listed.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            listed = self.list();
        }
        listed.map_err(|why| format!("cannot tell which containers there are already: {why}"))
    }

    /// Every container it knows in its state, with its status (`running`, `stopped`, `created`, `paused`).
    pub(crate) fn list(&self) -> Result<BTreeMap<String, String>, String> {
        let json = self.call(&["list", "--format", "json"])?;
        let all: Option<Vec<serde_json::Value>> = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        let status = |c: &serde_json::Value| -> Option<(String, String)> {
            Some((c.get("id")?.as_str()?.to_owned(), c.get("status")?.as_str()?.to_owned()))
        };
        Ok(all.unwrap_or_default().iter().filter_map(status).collect())
    }
}

/// The state folder `dir`'s runtime keeps.
pub(crate) fn state(dir: &Path) -> PathBuf {
    dir.join("state")
}

/// A word the shell reads as itself, whatever is in it: `'...'`, with any `'` closed, escaped and reopened.
pub(crate) fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Where runsc writes what it says of the containers it keeps in `state`, in tests.
    pub(crate) fn debug_log(state: &Path) -> PathBuf {
        state.with_file_name("runsc-debug")
    }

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

    #[test]
    fn calls_runsc_on_the_network_it_is_started_in_and_rootless_only_to_run_where_the_agent_is_not_root() {
        let oci = |engine, rootless| Oci { engine, state: PathBuf::from("/data/state"), rootless };
        // Tests have runsc say what it does beside its state; that is no part of what a server runs.
        let words = |words: Vec<OsString>| {
            let words = words.iter().map(|w| w.to_string_lossy().into_owned()).collect::<Vec<_>>();
            words.into_iter().filter(|w| !w.starts_with("--debug")).collect::<Vec<_>>()
        };
        assert_eq!(words(oci(Engine::Runc, true).to_run()), ["runc", "--root", "/data/state"]);
        let gvisor = oci(Engine::Gvisor { platform: Some("ptrace".to_owned()) }, true);
        let every = ["runsc", "--root", "/data/state", "--network=host", "--platform=ptrace"];
        assert_eq!(words(gvisor.words()), every);
        assert_eq!(words(gvisor.to_run()), [&every[..], &["--rootless"]].concat());
        let default = oci(Engine::Gvisor { platform: None }, false);
        assert_eq!(words(default.to_run()), ["runsc", "--root", "/data/state", "--network=host"]);
    }

    #[test]
    fn describes_the_engine_for_a_person() {
        assert_eq!(Engine::Runc.describe(), "runc");
        assert_eq!(Engine::Gvisor { platform: None }.describe(), "gVisor (runsc)");
        let ptrace = Engine::Gvisor { platform: Some("ptrace".to_owned()) };
        assert_eq!(ptrace.describe(), "gVisor (runsc, on its ptrace platform)");
    }
}
