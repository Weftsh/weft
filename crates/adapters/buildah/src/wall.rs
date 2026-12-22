//! The wall a Dockerfile's build runs behind (decision 0220): buildah itself is behind it, not its `RUN` steps alone,
//! since it is buildah that fetches what an `ADD` or a `FROM` names, and buildah that a step asks for the network it runs
//! in.
//!
//! It is a network of the build's own, the one a build command's container has (`weft_domain::container_network`):
//! pasta joins it to the server's, so the internet, the server's DNS and a proxy on its loopback are reached as
//! before, and what no container may reach is refused in it before buildah starts. With it come mounts of the build's
//! own, in which the agent's data folder holds only what the build is given, and a process namespace, so all of it
//! ends with pasta. The programs are the server's and nothing is copied: it is up in tens of milliseconds.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use weft_domain::container_network::{addressing, outward, refusing, resolver};
use weft_os::PrivateDir;

/// Raises the wall, then becomes the program it is given.
const SCRIPT: &str = include_str!("wall.sh");

/// In the run's own folder once the wall stands.
const UP: &str = "up";

/// Where the wall's programs are (`ip`, `nft`, `mount`, `pasta`), after whatever the agent's own `PATH` holds.
const PROGRAMS: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// One program to run behind the wall.
pub(crate) struct Behind<'a> {
    /// The agent's data folder.
    pub(crate) data: &'a Path,
    /// What of it the program sees, each as its canonical path; what lies elsewhere is seen as it is.
    pub(crate) seen: &'a [PathBuf],
    /// A folder of this run's own, outside the data folder.
    pub(crate) own: &'a PrivateDir,
    /// The program's `TMPDIR`.
    pub(crate) tmp: &'a Path,
    /// The folder it runs in.
    pub(crate) cwd: &'a Path,
    /// The file what it prints is added to.
    pub(crate) log: &'a Path,
}

impl Behind<'_> {
    /// What gives a command root over mounts of its own, which the wall is made in: the namespaces buildah makes for
    /// a user who is not root, and for root mounts apart from the server's.
    pub(crate) fn entry(root: bool, buildah: &Path) -> (&Path, [&'static str; 2]) {
        if root { (Path::new("unshare"), ["--mount", "--"]) } else { (buildah, ["unshare", "--"]) }
    }

    /// Adds to `command`, which starts [`Behind::entry`]'s program, all that comes after that program: the wall, then
    /// `program` and its `args`.
    pub(crate) fn raise(
        &self,
        command: &mut Command,
        (root, entry): (bool, [&str; 2]),
        program: &Path,
        args: &[OsString],
    ) -> std::io::Result<()> {
        let server = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
        std::fs::write(self.own.join("resolv.conf"), resolver(&server))?;
        let passed: Vec<(String, String)> = std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect();
        let ipv6 = Path::new("/proc/net/if_inet6").exists();
        let seen: Vec<&Path> =
            self.seen.iter().filter_map(|path| path.strip_prefix(self.data).ok()).collect();
        let path =
            std::env::var("PATH").map_or_else(|_| PROGRAMS.to_owned(), |own| format!("{own}:{PROGRAMS}"));
        command
            .env("PATH", path)
            .args(entry)
            .arg("pasta")
            .args(pasta(root, ipv6, &outward(&passed, &[])))
            .args(["--", "sh", "-c", SCRIPT, "weft-wall", &refusing()])
            .args([self.own.path(), self.data, self.tmp, self.cwd, self.log])
            .arg(seen.len().to_string())
            .args(seen)
            .arg(program)
            .args(args);
        Ok(())
    }

    /// Whether the wall stood, and so whether what the command says is the program's.
    pub(crate) fn stood(&self) -> bool {
        self.own.join(UP).exists()
    }
}

/// How pasta makes the network: nothing let in, and of the server's loopback only the ports in `outward` let out. In
/// the user namespace its caller made (`--netns-only`), as whom it runs already; root's would else become `nobody`,
/// who may not set the network up.
fn pasta(root: bool, ipv6: bool, outward: &[u16]) -> Vec<String> {
    let ports: Vec<String> = outward.iter().map(u16::to_string).collect();
    let ports = if ports.is_empty() { "none".to_owned() } else { ports.join(",") };
    let mut args = vec!["--foreground", "--config-net", "--quiet", "--netns-only"];
    args.extend(addressing(ipv6));
    args.extend(["--tcp-ports", "none", "--udp-ports", "none", "--udp-ns", "none", "--tcp-ns", &ports]);
    if root {
        args.extend(["--runas", "0:0"]);
    }
    args.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
#[path = "wall_tests.rs"]
mod wall_tests;
