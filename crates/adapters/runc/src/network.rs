//! An image app's network (decision 0077): namespaces of its own, joined to the server's network by pasta.
//!
//! pasta makes them, run as the user the app runs as on the server (never root): a user namespace whose root is
//! that user and no one else, and a network inside it, which it configures and then runs a holder in (`sleep`, see
//! `HOLDING`) for the app's container to join. pasta, not a program of Weft's, makes them because Ubuntu (from 24.04) gives a user
//! namespace made by an unprivileged program no capabilities, and so no network of its own inside, unless an
//! AppArmor profile lets that program make one: pasta's does. pasta and the holder stay as long as the app: pasta
//! ends when the holder does, which `disconnect` ends.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::image::{DNS, INSIDE};

/// What pasta is given of an environment: where programs are, and none of the agent's settings.
const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// The files in an image app's bundle that name pasta's pid and the holder's, for `disconnect`.
const PASTA: &str = "pasta.pid";
const HOLDER: &str = "holder.pid";

/// What pasta runs to hold the namespaces: `sleep`, started by `sh`. pasta's AppArmor profile (Ubuntu 26.04) lets
/// it run only a program in `/usr/bin` or `/bin`, judged by where a link leads, and 26.04's `sleep` is Rust's
/// coreutils, a link into `/usr/lib/cargo/bin/coreutils`; `sh` (dash) is a file in `/usr/bin`, which the profile
/// runs unconfined, and so free to run `sleep`.
const HOLDING: [&str; 3] = ["sh", "-c", "exec sleep infinity"];

/// Makes the namespaces an image app's container joins, owned by `user` on the server, joined to the server's
/// network: pasta listens on the server's loopback on `port` and forwards to `inside`, answers DNS at `DNS` with the
/// server's resolver, and carries outgoing connections as the server's own; nothing else. `root`: whether the agent
/// is. The pid of the process that holds them as long as the app runs, by which runc finds them.
pub(crate) fn connect(
    bundle: &Path,
    user: (u32, u32),
    root: bool,
    (port, inside): (u16, u16),
) -> Result<u32, String> {
    let errors = Errors::make().map_err(|e| format!("cannot make a file for pasta's errors: {e}"))?;
    let mut pasta = if root {
        // As the app's user, with no capabilities: what pasta faces is whatever the app sends.
        let mut setpriv = Command::new("setpriv");
        setpriv.arg(format!("--reuid={}", user.0)).arg(format!("--regid={}", user.1)).args([
            "--clear-groups",
            "--",
            "pasta",
        ]);
        setpriv
    } else {
        Command::new("pasta")
    };
    pasta
        .env_clear()
        .env("PATH", PATH)
        .args(["--foreground", "--config-net", "--quiet", "--no-map-gw", "--dns-forward", DNS])
        .args(["--tcp-ports", &format!("127.0.0.1/{port}:{inside}")])
        .args(["--udp-ports", "none", "--tcp-ns", "none", "--udp-ns", "none", "--"])
        .args(HOLDING)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(errors.file().map_err(|e| format!("cannot open pasta's errors: {e}"))?);
    // A group of its own: a signal to the agent's (Ctrl-C, where it was started by hand) never ends the app's.
    std::os::unix::process::CommandExt::process_group(&mut pasta, 0);
    let mut pasta = pasta.spawn().map_err(|e| format!("cannot run pasta: {e}"))?;
    let holder = held(&mut pasta, &errors).inspect_err(|_| {
        drop(pasta.kill());
        drop(pasta.wait());
    })?;
    let written = [(PASTA, pasta.id()), (HOLDER, holder)]
        .into_iter()
        .map(|(file, pid)| (file, pid.to_string()))
        .chain([(INSIDE, inside.to_string())])
        .try_for_each(|(file, text)| std::fs::write(bundle.join(file), text));
    // Reaped when it ends, with the holder: nothing else waits for it.
    std::thread::spawn(move || drop(pasta.wait()));
    if let Err(error) = written {
        disconnect(bundle);
        end(holder);
        return Err(format!("cannot keep the app's network beside it: {error}"));
    }
    Ok(holder)
}

/// Waits for pasta to have made and configured the namespaces, which it has once it runs the holder in them
/// (`sleep`, its child); says why it did not, from what it printed, if it ends first.
fn held(pasta: &mut Child, errors: &Errors) -> Result<u32, String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(Some(status)) = pasta.try_wait() {
            let said = std::fs::read_to_string(errors.path()).unwrap_or_default();
            return Err(format!("pasta could not make the app's network ({status}): {}", said.trim()));
        }
        if let Some(holder) = child_named(pasta.id(), "sleep") {
            return Ok(holder);
        }
        if Instant::now() > deadline {
            return Err("pasta never made the app's network".to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A process `parent` started, by its name: read from each process's `/proc/<pid>/stat`.
fn child_named(parent: u32, name: &str) -> Option<u32> {
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
        let (named, state, ppid) = parsed(&stat)?;
        (named == name && state != 'Z' && ppid == parent).then_some(pid)
    })
}

/// A `/proc/<pid>/stat` line (`<pid> (<name>) <state> <ppid> ...`) as its name, state and parent.
pub(crate) fn parsed(stat: &str) -> Option<(&str, char, u32)> {
    let (head, rest) = stat.rsplit_once(')')?;
    let (_, name) = head.split_once('(')?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    Some((name, state, fields.next()?.parse().ok()?))
}

/// A file under `/tmp` that pasta prints to, read if it does not start, then removed: `/tmp` is the one folder
/// Ubuntu's AppArmor profile for pasta (from 26.04) lets it write to, an inherited file included. In a folder of
/// the agent's own, made here (never one that was there).
struct Errors(std::path::PathBuf);

impl Errors {
    fn make() -> std::io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let name = format!("weft-pasta-{}-{}", std::process::id(), nanos.as_nanos());
        let path = Path::new("/tmp").join(name);
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> std::path::PathBuf {
        self.0.join("errors")
    }

    fn file(&self) -> std::io::Result<std::fs::File> {
        std::fs::File::options().write(true).create_new(true).open(self.path())
    }
}

impl Drop for Errors {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

/// Ends an image app's network, if it is still there, and waits for pasta to let go of the app's port on the
/// server: when the container stops, or was not started. Ending the holder ends pasta.
pub(crate) fn disconnect(bundle: &Path) {
    let pid = |file: &str| std::fs::read_to_string(bundle.join(file)).ok()?.trim().parse::<u32>().ok();
    if let Some(holder) = pid(HOLDER) {
        end(holder);
    }
    if let Some(pasta) = pid(PASTA) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while pasta_runs(pasta) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if pasta_runs(pasta) {
            drop(Command::new("kill").args(["-KILL", &pasta.to_string()]).output());
        }
    }
    for file in [HOLDER, PASTA] {
        drop(std::fs::remove_file(bundle.join(file)));
    }
}

/// Ends the holder, if `pid` still is one: with `KILL`, the one signal it takes from outside the namespace of
/// processes pasta may give it, where it is the first.
fn end(pid: u32) {
    let holder = std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .is_ok_and(|stat| parsed(&stat).is_some_and(|(name, state, _)| name == "sleep" && state != 'Z'));
    if holder {
        drop(Command::new("kill").args(["-KILL", &pid.to_string()]).output());
    }
}

/// Whether `pid` is a pasta still running: not a pid the system has since given another program, nor one that has
/// ended and waits to be reaped.
fn pasta_runs(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| running_pasta(&stat))
}

/// Whether a `/proc/<pid>/stat` line is a pasta's that has not ended.
pub(crate) fn running_pasta(stat: &str) -> bool {
    parsed(stat).is_some_and(|(name, state, _)| (name == "pasta" || name == "pasta.avx2") && state != 'Z')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_running_pasta_from_its_stat_line() {
        assert!(running_pasta("2855 (pasta.avx2) S 1 2854 2854 0 -1 4194624 92 0 0 0"));
        assert!(running_pasta("2855 (pasta) R 1 2854"));
        assert!(!running_pasta("2855 (pasta) Z 1 2854"), "ended, waiting to be reaped");
        assert!(!running_pasta("2855 (nc) S 1 2854"), "its pid since given another program");
        assert!(!running_pasta("2855 (not pasta) S 1"));
        assert!(!running_pasta(""));
        assert!(!pasta_runs(std::process::id()));
    }

    #[test]
    fn reads_a_process_name_state_and_parent_from_its_stat_line() {
        assert_eq!(parsed("2856 (sleep) S 2855 2854 2854 0"), Some(("sleep", 'S', 2855)));
        assert_eq!(parsed("7 (a (b) c) R 1 7"), Some(("a (b) c", 'R', 1)), "a name may hold brackets");
        assert_eq!(parsed("7 (sleep)"), None);
    }

    /// pasta is handed the file open, so only the agent need reach it: a folder no one else may enter, whose
    /// file is the agent's own, made here; both gone once dropped.
    #[test]
    fn keeps_pastas_errors_in_a_folder_of_the_agents_own() {
        use std::os::unix::fs::MetadataExt;
        let errors = Errors::make().unwrap();
        let me = std::fs::metadata("/proc/self").unwrap();
        let meta = std::fs::metadata(&errors.0).unwrap();
        assert_eq!((meta.uid(), meta.mode() & 0o7777), (me.uid(), 0o700));
        drop(errors.file().unwrap());
        assert!(errors.file().is_err(), "a file that was there is never opened");
        let folder = errors.0.clone();
        drop(errors);
        assert!(!folder.exists(), "removed once pasta has started");
    }

    /// pasta may run only what its AppArmor profile allows, `/{usr/,}bin/** Ux`, judged by where a link leads: the
    /// holder's first program is found as pasta finds it, on its `PATH`, and must lead there. On Ubuntu 26.04
    /// `sleep` does not (it leads into `/usr/lib/cargo/bin/coreutils`), and pasta said "Failed to start command or
    /// shell: Permission denied".
    #[test]
    fn holds_the_network_with_a_program_pastas_apparmor_profile_lets_it_run() {
        let program = HOLDING[0];
        let found = PATH.split(':').map(|dir| Path::new(dir).join(program)).find(|path| path.is_file());
        let real = std::fs::canonicalize(found.unwrap()).unwrap();
        assert!(
            real.starts_with("/usr/bin") || real.starts_with("/bin"),
            "{program} leads to {}",
            real.display()
        );
    }

    /// The holder is found as pasta's own child by name, never another program's.
    #[test]
    fn finds_a_child_by_its_name() {
        let mut child = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        let me = std::process::id();
        crate::runtime::tests::eventually(|| child_named(me, "sleep") == Some(child.id()));
        assert_eq!(child_named(me, "nc"), None);
        assert_eq!(child_named(child.id(), "sleep"), None);
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
