//! An image app's network (decision 0077): namespaces of its own, joined to the server's network by pasta.
//!
//! They are made before its container is, by a process that holds them until pasta and runc have joined: a user
//! namespace owned by the user the app runs as on the server, whose root is that user and no one else, and a
//! network inside it. They are that user's because pasta, which faces whatever the app sends, runs as that user
//! (never root) and can join only namespaces its user owns; runc, as root or as that same user, joins them too.
//! The agent writes the namespace's user map from outside, so the holder does nothing but exist.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::image::{DNS, INSIDE};

/// What the holder and pasta are given of an environment: where programs are, and none of the agent's settings.
const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// The file in an image app's bundle that pasta writes its pid to, for `disconnect`.
const PASTA: &str = "pasta.pid";

/// How long the holder lives, in seconds, should the agent stop before ending it: pasta and runc join in moments.
const HOLD: &str = "600";

/// The namespaces an image app's container joins, held by a process of their own (`sleep`) until it has: from
/// then on its processes hold them, and the holder ends when this is dropped.
pub(crate) struct Network {
    holder: Child,
}

impl Network {
    /// Makes the namespaces, owned by `user` on the server, and joins them to the server's network: pasta listens
    /// on the server's loopback on `port` and forwards to `inside`, answers DNS at `DNS` with the server's
    /// resolver, and carries outgoing connections as the server's own; nothing else. `root`: whether the agent is.
    pub(crate) fn make(
        bundle: &Path,
        user: (u32, u32),
        root: bool,
        (port, inside): (u16, u16),
    ) -> Result<Self, String> {
        let mut holder = if root {
            // As the app's user, so the namespaces are that user's, keeping CAP_SYS_ADMIN alone: Ubuntu (from
            // 24.04) gives a user namespace made without it no capabilities, and so no network of its own inside.
            let mut setpriv = Command::new("setpriv");
            setpriv.arg(format!("--reuid={}", user.0)).arg(format!("--regid={}", user.1)).args([
                "--clear-groups",
                "--inh-caps=+sys_admin",
                "--ambient-caps=+sys_admin",
                "--",
                "unshare",
            ]);
            setpriv
        } else {
            Command::new("unshare")
        };
        holder
            .env_clear()
            .env("PATH", PATH)
            .args(["--user", "--net", "--", "sleep", HOLD])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let holder = holder.spawn().map_err(|e| format!("cannot run unshare: {e}"))?;
        let mut network = Self { holder };
        network.held()?;
        let pid = network.pid();
        for (file, text) in maps(user) {
            std::fs::write(format!("/proc/{pid}/{file}"), text)
                .map_err(|e| format!("cannot write the app's user namespace's {file}: {e}"))?;
        }
        join(pid, bundle, user, root, (port, inside))?;
        std::fs::write(bundle.join(INSIDE), inside.to_string()).map_err(|e| e.to_string())?;
        Ok(network)
    }

    /// The holder's pid, by which runc finds the namespaces.
    pub(crate) fn pid(&self) -> u32 {
        self.holder.id()
    }

    /// Waits for the holder to hold them: once `unshare` has made the namespaces, it becomes `sleep` (as `setpriv`
    /// became `unshare`, in the same process).
    fn held(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Ok(Some(status)) = self.holder.try_wait() {
                let mut said = String::new();
                if let Some(mut errors) = self.holder.stderr.take() {
                    drop(errors.read_to_string(&mut said));
                }
                return Err(format!(
                    "unshare could not make the app's namespaces ({status}): {}",
                    said.trim()
                ));
            }
            let name = std::fs::read_to_string(format!("/proc/{}/comm", self.pid())).unwrap_or_default();
            if name.trim() == "sleep" {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err("unshare never made the app's namespaces".to_owned());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        drop(self.holder.kill());
        drop(self.holder.wait());
    }
}

/// What the agent writes into the holder's `/proc` folder: root inside is `user` on the server and no one else
/// is anyone there, and no process inside may change its groups.
pub(crate) fn maps((uid, gid): (u32, u32)) -> [(&'static str, String); 3] {
    [("setgroups", "deny".to_owned()), ("uid_map", format!("0 {uid} 1")), ("gid_map", format!("0 {gid} 1"))]
}

/// Joins the namespaces `holder` holds to the server's network with pasta, which runs in the background as
/// `user` (as the agent's own user where the agent is not root) and stays when the holder ends. Its pid is kept
/// in the bundle for `disconnect`.
fn join(
    holder: u32,
    bundle: &Path,
    user: (u32, u32),
    root: bool,
    (port, inside): (u16, u16),
) -> Result<(), String> {
    let written =
        Written::make(user, root).map_err(|e| format!("cannot make a folder for pasta's pid: {e}"))?;
    let mut pasta = Command::new("pasta");
    pasta
        .env_clear()
        .env("PATH", PATH)
        .args(["--config-net", "--quiet", "--no-map-gw", "--no-netns-quit", "--dns-forward", DNS])
        .args(["--tcp-ports", &format!("127.0.0.1/{port}:{inside}")])
        .args(["--udp-ports", "none", "--tcp-ns", "none", "--udp-ns", "none", "--pid"])
        .arg(written.file())
        .stdin(Stdio::null());
    if root {
        pasta.arg("--runas").arg(format!("{}:{}", user.0, user.1));
    }
    let out = pasta.arg(holder.to_string()).output().map_err(|e| format!("cannot run pasta: {e}"))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(format!("pasta could not join the app's network to the server's: {said}"));
    }
    let pid = std::fs::read_to_string(written.file()).unwrap_or_default();
    let pid: u32 = pid.trim().parse().map_err(|_| "pasta started but did not say its pid".to_owned())?;
    std::fs::write(bundle.join(PASTA), pid.to_string()).map_err(|e| e.to_string())
}

/// A folder of its own for the file pasta writes its pid to as it starts, removed once read. It is under `/tmp`, the
/// one folder Ubuntu's AppArmor profile for pasta (from 26.04) lets it write in whatever user it runs as. pasta
/// makes the file itself: as root before it becomes `user` (26.04's), or as `user` (24.04's). So the folder is the
/// agent's, which root may write in without overriding anyone's permissions (the profile grants it no such
/// capability), and open to `user`'s group, nothing else; and the file is never one another user made, which
/// Ubuntu forbids root to open in `/tmp` itself (`fs.protected_regular`).
struct Written(std::path::PathBuf);

impl Written {
    fn make(user: (u32, u32), root: bool) -> std::io::Result<Self> {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let name = format!("weft-pasta-{}-{}", std::process::id(), nanos.as_nanos());
        let path = Path::new("/tmp").join(name);
        // Made here, never one that was there: another user's would be refused, not followed.
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        let written = Self(path);
        if root {
            std::os::unix::fs::lchown(&written.0, None, Some(user.1))?;
            std::fs::set_permissions(&written.0, std::fs::Permissions::from_mode(0o770))?;
        }
        Ok(written)
    }

    fn file(&self) -> std::path::PathBuf {
        self.0.join(PASTA)
    }
}

impl Drop for Written {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

/// Ends the pasta an image app's network was joined by, if it still runs, and waits for it to let go of the app's
/// port on the server: when the container stops, or was not started.
pub(crate) fn disconnect(bundle: &Path) {
    let file = bundle.join(PASTA);
    let pid = std::fs::read_to_string(&file).ok().and_then(|text| text.trim().parse::<u32>().ok());
    if let Some(pid) = pid.filter(|pid| pasta_runs(*pid)) {
        drop(Command::new("kill").args(["-TERM", &pid.to_string()]).output());
        let deadline = Instant::now() + Duration::from_secs(2);
        while pasta_runs(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if pasta_runs(pid) {
            drop(Command::new("kill").args(["-KILL", &pid.to_string()]).output());
        }
    }
    drop(std::fs::remove_file(file));
}

/// Whether `pid` is a pasta still running: not a pid the system has since given another program, nor one that has
/// ended and waits to be reaped.
fn pasta_runs(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| running_pasta(&stat))
}

/// Whether a `/proc/<pid>/stat` line (`<pid> (<name>) <state> ...`) is a pasta's that has not ended.
pub(crate) fn running_pasta(stat: &str) -> bool {
    let Some((head, rest)) = stat.rsplit_once(')') else { return false };
    let named = head.split_once('(').is_some_and(|(_, name)| name == "pasta" || name == "pasta.avx2");
    named && !rest.trim_start().starts_with('Z')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_root_inside_to_the_apps_user_alone_with_its_groups_fixed() {
        let written = maps((1001, 1002));
        assert_eq!(
            written.map(|(file, text)| format!("{file}: {text}")),
            ["setgroups: deny", "uid_map: 0 1001 1", "gid_map: 0 1002 1"],
            "setgroups first: a map of groups is refused after it"
        );
    }

    /// pasta makes its pid file there, as root (Ubuntu 26.04's) or as the app's user (24.04's): where the agent is
    /// root, a folder root owns and the app's group may write in, which no one else may enter; otherwise the agent's
    /// alone, as pasta runs as the agent's user.
    #[test]
    fn makes_a_folder_for_pastas_pid_that_root_and_the_apps_group_alone_write_in() {
        use std::os::unix::fs::MetadataExt;
        let me = std::fs::metadata("/proc/self").unwrap();
        let root = me.uid() == 0;
        let written = Written::make((1001, 1002), root).unwrap();
        let meta = std::fs::metadata(&written.0).unwrap();
        let wanted = if root { (0, 1002, 0o770) } else { (me.uid(), me.gid(), 0o700) };
        assert_eq!((meta.uid(), meta.gid(), meta.mode() & 0o7777), wanted);
        assert!(
            !written.file().exists(),
            "pasta makes the file: one it did not make, root may not open in /tmp"
        );
        std::fs::write(written.file(), "42").unwrap();
        let folder = written.0.clone();
        drop(written);
        assert!(!folder.exists(), "removed once read");
    }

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
}
