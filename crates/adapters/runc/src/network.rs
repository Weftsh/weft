//! A container's network of its own (decisions 0077 and 0166): namespaces of its own, joined to the server's by pasta.
//!
//! pasta makes them as the container's user (never root): a user namespace whose root is that user, and a network
//! inside it with a holder (`sleep`, see `HOLDING`) for the container to join. Ubuntu (from 24.04) gives an
//! unprivileged user namespace no capabilities unless an AppArmor profile allows it — pasta's does. pasta and the
//! holder stay as long as the container; `disconnect` ends them.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use weft_os::output_within;

use crate::cli::QUICK;
use crate::isolation::{ADDRESSES, DNS, Forwards, NETMASK};
use crate::procs::{Proc, child_named};

/// What pasta is given of an environment: where programs are, and none of the agent's settings.
pub(crate) const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

#[path = "network_upgrade.rs"]
mod upgrade;
#[path = "network_version.rs"]
mod version;

/// Upgrades pasta when this process is root on Ubuntu 24.04, then refuses any pasta still too old for TCP
/// keep-alives (decision 0202). Called when the runtime service starts and before each new network.
/// Ok(true) when this call installed a newer package; live pasta processes are never killed (decision 0207).
pub(crate) fn ensure_keeps_tcp_alive() -> Result<bool, String> {
    version::keeps_tcp_alive()
}

pub(crate) use upgrade::pasta_binary_replaced;

/// The files in a container's bundle that keep pasta and the holder (`Proc::kept`), for `disconnect`.
pub(crate) const PASTA: &str = "pasta.pid";
const HOLDER: &str = "holder.pid";

/// pasta's names as the system knows it: its own, or the build Debian's and Ubuntu's `pasta` runs on a processor that
/// has AVX2.
pub(crate) const PASTAS: [&str; 2] = ["pasta", "pasta.avx2"];

/// The holder's name, once its `sh` has run it (`HOLDING`).
const HOLDS: [&str; 1] = ["sleep"];

/// The file in an app's bundle that names the port it listens on inside its network, for `listening_in`.
pub(crate) const INSIDE: &str = "inside-port";

/// The script that refuses, in the network it runs in, what a container may never reach, by routes that prohibit it:
/// every link-local address but the network's own four (`169.254.1.0/30`, pasta at `.1`, the container at `.2`), where
/// every cloud's metadata service answers (`169.254.169.254`) with what a server Weft made was given at its first boot,
/// its agent's key among it, and what a server someone brought may do in its cloud, with AWS's DNS, time and
/// containers' services beside it; and, where the kernel has IPv6, the addresses AWS's and Google's metadata services
/// answer at (`fd00:ec2::254`, `fd20:ce::254`). Each range is narrower than the network's own (`isolation::NETMASK`),
/// so it wins over it and leaves it in place; `replace`, so a network that refuses them already is left as it is. Run
/// as root of the namespaces pasta made, which a container (no capabilities) cannot take them from. The server's own
/// programs still reach them, pasta's DNS among them: it asks the server's resolver from outside the network.
macro_rules! refusing {
    () => {
        concat!(
            "printf 'route replace prohibit %s\\n' 169.254.0.0/24 169.254.1.4/30 169.254.1.8/29 169.254.1.16/28 ",
            "169.254.1.32/27 169.254.1.64/26 169.254.1.128/25 169.254.2.0/23 169.254.4.0/22 169.254.8.0/21 ",
            "169.254.16.0/20 169.254.32.0/19 169.254.64.0/18 169.254.128.0/17 | ip -batch - && ",
            "{ ! [ -e /proc/net/if_inet6 ] || printf 'route replace prohibit %s\\n' fd00:ec2::254 fd20:ce::254 ",
            "| ip -6 -batch -; }"
        )
    };
}

/// What pasta runs to hold the namespaces: `sleep`, started by `sh`, once `sh` has refused what the network may never
/// reach (`refusing!`). pasta's AppArmor profile (Ubuntu 26.04) lets it run only a program in `/usr/bin` or `/bin`,
/// judged by where a link leads, and 26.04's `sleep` is Rust's coreutils, a link into `/usr/lib/cargo/bin/coreutils`;
/// `sh` (dash) is a file in `/usr/bin`, which the profile runs unconfined, and so free to run `ip` and `sleep`.
const HOLDING: [&str; 3] = ["sh", "-c", concat!(refusing!(), " && exec sleep infinity")];

/// Refuses again what a network made now refuses (`refusing!`), in the network an earlier runtime made for a container
/// it takes over: an app started before networks refused it (an agent upgraded with its apps running) is held to it
/// at once, not only once it next starts. Entered through the holder, as root (`root`), or else as the runtime's user,
/// whom pasta's user namespace maps to its root (keeping its credentials: that namespace refuses `setgroups`).
pub(crate) fn refuse_again(bundle: &Path, root: bool) -> Result<(), String> {
    let kept =
        std::fs::read_to_string(bundle.join(HOLDER)).map_err(|e| format!("its network is not kept: {e}"))?;
    let holder = Proc::read(&kept).filter(|holder| holder.runs_as(&HOLDS)).ok_or("its network is gone")?;
    let said = output_within(&mut refusing_again(holder.pid, root), QUICK)
        .map_err(|e| format!("cannot run nsenter: {e}"))?;
    if said.status.success() {
        Ok(())
    } else {
        Err(format!("{}: {}", said.status, String::from_utf8_lossy(&said.stderr).trim()))
    }
}

/// What runs `refusing!` again in the network the holder `holder` holds, as `refuse_again` says.
pub(crate) fn refusing_again(holder: u32, root: bool) -> Command {
    let mut nsenter = Command::new("nsenter");
    nsenter.env_clear().env("PATH", PATH).args(["--target", &holder.to_string()]);
    if !root {
        nsenter.args(["--user", "--preserve-credentials"]);
    }
    nsenter.args(["--net", "--", "sh", "-c", refusing!()]).stdin(Stdio::null());
    nsenter
}

/// What asks pasta to hand a connection forwarded in from the server's loopback to the app on its own loopback.
const TO_ITS_LOOPBACK: &str = "--host-lo-to-ns-lo";

/// What pasta is asked so that the router's connection reaches an app on the app's own loopback, from its loopback, as
/// it did on the server's network: an app that listens on `127.0.0.1` or `localhost` is reached as it always was.
/// pasta did so by default until 2024 (Ubuntu 24.04's does); since then it hands such a connection to the network's
/// own address unless asked (Ubuntu 26.04's), where an app on its loopback is never reached and the router
/// sees the connection reset. Asked wherever pasta takes the option.
fn to_its_loopback() -> &'static [&'static str] {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    if *KNOWN.get_or_init(|| takes_its_loopback_option(PATH)) { &[TO_ITS_LOOPBACK] } else { &[] }
}

/// Whether the pasta found on `path` takes [`TO_ITS_LOOPBACK`]: given it and then `--version`, a pasta that knows it
/// says its version and succeeds, and one that does not fails at the option, before it reads `--version`. Asked by how
/// it ends, never by what it prints: Debian 13's pasta leaves with `_exit` and its output unflushed, so what reaches a
/// pipe is cut short, and its `--help` loses this option.
fn takes_its_loopback_option(path: &str) -> bool {
    let mut asked = Command::new("pasta");
    asked.env_clear().env("PATH", path).args([TO_ITS_LOOPBACK, "--version"]);
    output_within(&mut asked, QUICK).is_ok_and(|ended| ended.status.success())
}

/// Makes the namespaces a container joins, owned by `user` on the server, joined to the server's network: pasta
/// forwards what `forwards` names between them and the server's loopback (an app's port in, a proxy's out), answers
/// DNS at `DNS` with the server's resolver, and carries outgoing connections as the server's own; nothing else of the
/// server's loopback is in reach, through its gateway or otherwise. The network's addresses are its own (`ADDRESSES`),
/// so the server's are outside it. `root`: whether the agent is. The pid of the process that holds them as long as the
/// container runs, by which runc finds them.
pub(crate) fn connect(
    bundle: &Path,
    user: (u32, u32),
    root: bool,
    forwards: &Forwards,
) -> Result<u32, String> {
    ensure_keeps_tcp_alive()?;
    let errors = Errors::make().map_err(|e| format!("cannot make a file for pasta's errors: {e}"))?;
    let mut pasta = if root {
        // As the container's user, with no capabilities: what pasta faces is whatever the container sends.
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
        .args(["--address", ADDRESSES[0], "--netmask", NETMASK, "--gateway", DNS, "--address", ADDRESSES[1]])
        .args(to_its_loopback())
        .args(["--tcp-ports", &forwards.inward()])
        .args(["--udp-ports", "none", "--tcp-ns", &forwards.outward(), "--udp-ns", "none", "--"])
        .args(HOLDING)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(errors.file().map_err(|e| format!("cannot open pasta's errors: {e}"))?);
    // A group of its own: a signal to the agent's (Ctrl-C, where it was started by hand) never ends a container's.
    std::os::unix::process::CommandExt::process_group(&mut pasta, 0);
    let mut pasta = pasta.spawn().map_err(|e| format!("cannot run pasta: {e}"))?;
    let made = held(&mut pasta, &errors).and_then(|holder| {
        let known = (Proc::now(pasta.id()), Proc::now(holder));
        let (Some(pasta), Some(holder)) = known else { return Err("pasta ended as it started".to_owned()) };
        Ok((pasta, holder))
    });
    let (kept, holder) = match made {
        Ok(made) => made,
        Err(error) => {
            // Nothing is left to wait for, and it is reaped here.
            drop(weft_os::wait_within(&mut pasta, Duration::ZERO));
            return Err(error);
        }
    };
    let written = [(PASTA, kept.kept()), (HOLDER, holder.kept())]
        .into_iter()
        .chain(forwards.inward.map(|(_, inside)| (INSIDE, inside.to_string())))
        .try_for_each(|(file, text)| std::fs::write(bundle.join(file), text));
    // Reaped when it ends, with the holder: nothing else waits for it, and it runs as long as its container does.
    // ast-grep-ignore: child-waited-on-without-a-limit
    std::thread::spawn(move || drop(pasta.wait()));
    if let Err(error) = written {
        disconnect(bundle);
        holder.kill_as(&HOLDS);
        return Err(format!("cannot keep its network beside it: {error}"));
    }
    Ok(holder.pid)
}

/// Waits for pasta to have made and configured the namespaces, which it has once it runs the holder in them
/// (`sleep`, its child); says why it did not, from what it printed, if it ends first.
fn held(pasta: &mut Child, errors: &Errors) -> Result<u32, String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(Some(status)) = pasta.try_wait() {
            let said = std::fs::read_to_string(errors.path()).unwrap_or_default();
            return Err(format!("pasta could not make its network ({status}): {}", said.trim()));
        }
        if let Some(holder) = child_named(pasta.id(), "sleep") {
            return Ok(holder);
        }
        if Instant::now() > deadline {
            return Err("pasta never made its network".to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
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

/// Ends a container's network, if it is still there, and waits for pasta to let go of the app's port on the server:
/// when the container stops, is snapshotted, or was not started, and when a bundle an earlier agent left is cleared.
/// Ending the holder ends pasta; a holder whose pasta ended first is ended all the same, since it keeps pasta's
/// sockets, the app's port on the server among them. Only the processes that were started are ended, never another
/// that the system has given one of their pids since.
pub(crate) fn disconnect(bundle: &Path) {
    let kept = |file: &str| Proc::read(&std::fs::read_to_string(bundle.join(file)).ok()?);
    // With `KILL`: the one signal the holder takes from outside the namespace of processes pasta gives it, where it
    // is the first.
    if let Some(holder) = kept(HOLDER) {
        holder.kill_as(&HOLDS);
    }
    if let Some(pasta) = kept(PASTA) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while pasta.runs_as(&PASTAS) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        pasta.kill_as(&PASTAS);
    }
    for file in [HOLDER, PASTA] {
        drop(std::fs::remove_file(bundle.join(file)));
    }
}

/// Whether a container's network still joins it to the server's: its pasta runs. Once pasta has ended (a crash, a kill
/// by hand), nothing reaches the app, though the holder it started keeps its sockets, so the app's port on the server
/// still takes connections that nothing answers. A container with no network kept has none to lose.
pub(crate) fn joined(bundle: &Path) -> bool {
    let kept = std::fs::read_to_string(bundle.join(PASTA)).ok();
    kept.and_then(|kept| Proc::read(&kept)).is_none_or(|pasta| pasta.runs_as(&PASTAS))
}

/// What an app whose network ended is said to have exited with, after its output.
pub(crate) const ENDED: &str =
    "its network ended (pasta is gone), so nothing could reach it: it starts again";

/// Whether the app `id` listens on its port inside its network; `None` for a container with no port forwarded in.
pub(crate) fn listening_in(runtime: &crate::RuncRuntime, id: &str) -> Option<bool> {
    let inside = std::fs::read_to_string(runtime.bundle(id).join(INSIDE)).ok()?;
    let port = inside.trim().parse().ok()?;
    // Not running (any more): nothing listens.
    let Some(pid) = first_pid(runtime, id) else { return Some(false) };
    Some(listening(pid, port).unwrap_or(false))
}

/// The container's first process, as runc says it.
pub(crate) fn first_pid(runtime: &crate::RuncRuntime, id: &str) -> Option<u32> {
    let state: serde_json::Value = serde_json::from_str(&runtime.call(["state", id]).ok()?).ok()?;
    state.get("pid")?.as_u64().and_then(|pid| u32::try_from(pid).ok()).filter(|pid| *pid > 0)
}

/// Whether something in the container's network (its first process is `pid`) listens on `port`; `None` where its
/// tables cannot be read.
pub(crate) fn listening(pid: u32, port: u16) -> Option<bool> {
    let tables: Vec<String> = ["net/tcp", "net/tcp6"]
        .iter()
        .filter_map(|table| std::fs::read_to_string(format!("/proc/{pid}/{table}")).ok())
        .collect();
    if tables.is_empty() {
        return None;
    }
    Some(tables.iter().flat_map(|t| t.lines().skip(1)).any(|line| listens_on(line, port)))
}

/// Whether a `/proc/net/tcp` line is a socket listening (state `0A`) on `port`.
fn listens_on(line: &str, port: u16) -> bool {
    let fields: Vec<&str> = line.split_whitespace().collect();
    let local = fields.get(1).and_then(|f| f.rsplit_once(':')).map(|(_, p)| p);
    local.and_then(|p| u16::from_str_radix(p, 16).ok()) == Some(port) && fields.get(3) == Some(&"0A")
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Debian 13's pasta writes its help and leaves with `_exit`, unflushed: read through a pipe, all that came after
    /// its first full buffers is lost, this option with it, and the agent left the option out (the VM test's router
    /// then had its connections to an app on its loopback reset). Whether pasta takes the option is asked of pasta.
    #[test]
    fn asks_pasta_whether_it_takes_the_option_not_what_its_help_says() {
        use std::os::unix::fs::PermissionsExt;
        let dir = weft_testkit::TempDir::new("pasta-option");
        let stand_in = |script: &str| {
            let pasta = dir.path().join("pasta");
            std::fs::write(&pasta, script).unwrap();
            std::fs::set_permissions(&pasta, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let path = dir.path().to_str().unwrap();
        // As Debian 13's: the help that reaches the pipe has lost the option, which it takes.
        stand_in(concat!(
            "#!/bin/sh\n",
            "[ \"$1\" = --help ] && { echo 'Usage: pasta [OPTION]...'; exit 0; }\n",
            "[ \"$1\" = --host-lo-to-ns-lo ] && [ \"$2\" = --version ] && { echo 'pasta 0.0~git20250503'; exit 0; }\n",
            "exit 1\n"
        ));
        assert!(takes_its_loopback_option(path), "a pasta that takes the option, whatever its help says");
        // As Ubuntu 24.04's: it knows no such option, and says so with its usage, failing.
        stand_in("#!/bin/sh\necho 'Usage: pasta [OPTION]...' >&2\nexit 1\n");
        assert!(!takes_its_loopback_option(path), "a pasta that refuses it");
    }

    #[test]
    fn finds_a_socket_listening_on_a_port_in_procs_table() {
        let header = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";
        let open =
            "   0: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 1 1";
        let connected =
            "   1: 0100007F:0BB8 0100007F:A1B2 01 00000000:00000000 00:00000000 00000000     0        0 2 1";
        let six = "   0: 00000000000000000000000000000000:0050 00000000000000000000000000000000:0000 0A 0 0 0 0 0 0 3 1";
        assert!(listens_on(open, 3000));
        assert!(!listens_on(open, 3001));
        assert!(!listens_on(connected, 3000), "a connection on the port is not a listener");
        assert!(listens_on(six, 80));
        assert!(!listens_on(header, 3000));
        assert_eq!(listening(u32::MAX, 3000), None, "no such process: cannot say");
    }
}

#[cfg(test)]
#[path = "network_tests.rs"]
pub(crate) mod attacks;
