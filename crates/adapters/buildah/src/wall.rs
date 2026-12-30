//! The wall a Dockerfile's build runs behind (decision 0220): buildah itself is behind it, not its `RUN` steps alone,
//! since it is buildah that fetches what an `ADD` or a `FROM` names, buildah that a step asks for the network it runs
//! in, and buildah that a step asks for a mount, of whatever buildah itself sees.
//!
//! It is a network of the build's own, the one a build command's container has (`weft_domain::container_network`):
//! pasta joins it to the server's, so the internet, the server's DNS and a proxy on its loopback are reached as
//! before, and what no container may reach is refused in it before buildah starts. With it come a root of the build's
//! own, which holds the server's programs and settings, read-only, and what the build is given, and nothing else of the
//! server, and a process namespace, so all of it ends with pasta. The programs are the server's and nothing is copied:
//! it is up in tens of milliseconds.
//!
//! What buildah is asked of a store afterwards (`Behind::close`) is asked in such a root too: the store's files are the
//! steps' to write, and buildah does what they say.

use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use weft_domain::container_network::{addressing, outward, refusing, resolver};
use weft_os::PrivateDir;

/// Raises the wall, then becomes the program it is given.
const SCRIPT: &str = include_str!("wall.sh");

/// Written to, in the run's own folder, once the wall stands.
const UP: &str = "up";

/// Where the wall's programs are (`ip`, `nft`, `mount`, `pasta`), after whatever the agent's own `PATH` holds.
const PROGRAMS: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// The server's own that a program needs to run at all, where they are folders: its programs and its settings, and
/// what the kernel says of it.
const SERVERS: [&str; 9] = ["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32", "/etc", "/sys"];

/// Of those, what is Weft's own: the agent's token is in its settings.
const WEFTS: &str = "/etc/weft";

/// Of the server's settings, the folder buildah makes there for root before its first build on a server, and stops
/// without: behind the wall it only reads them. Any other user's is among what its store holds.
const NETWORKS: &str = "containers/networks";

/// The devices every program may use, and the one a container's files may be served through.
const DEVICES: [&str; 7] =
    ["/dev/null", "/dev/zero", "/dev/full", "/dev/random", "/dev/urandom", "/dev/tty", "/dev/fuse"];

/// How a folder is put in the program's root, and how a file is, over the one there. What it only reads is made
/// read-only by `wall.sh` once it is mounted, as that takes knowing what else the mount is.
const FOLDER: &str = "rbind,X-mount.mkdir";
const FILE: &str = "bind";

/// What one program behind the wall is given.
pub(crate) struct Behind<'a> {
    /// The folders it reads, and never writes.
    pub(crate) reads: Vec<PathBuf>,
    /// The files in those that it is to find with nothing in them.
    pub(crate) blank: Vec<PathBuf>,
    /// The folders it may change.
    pub(crate) writes: Vec<PathBuf>,
    /// A folder of this run's own, which the program does not see.
    pub(crate) own: &'a PrivateDir,
    /// The program's `TMPDIR`.
    pub(crate) tmp: &'a Path,
    /// The folder it runs in.
    pub(crate) cwd: &'a Path,
    /// The pasta that makes its network.
    pub(crate) pasta: &'a Path,
}

impl Behind<'_> {
    /// What gives a command root over mounts of its own, which the wall is made in: the namespaces buildah makes for
    /// a user who is not root, and for root mounts apart from the server's.
    pub(crate) fn entry(root: bool, buildah: &Path) -> (&Path, [&'static str; 2]) {
        if root { (Path::new("unshare"), ["--mount", "--"]) } else { (buildah, ["unshare", "--"]) }
    }

    /// Makes in the server's settings, `etc`, what buildah finds there or makes itself, before the wall stands.
    pub(crate) fn settle(root: bool, etc: &Path) -> std::io::Result<()> {
        if root { std::fs::create_dir_all(etc.join(NETWORKS)) } else { Ok(()) }
    }

    /// Adds to `command`, which starts [`Behind::entry`]'s program, all that comes after that program: the wall, then
    /// `program` and its `args`, what it prints added to the file `log`.
    pub(crate) fn raise(
        &self,
        command: &mut Command,
        (root, entry): (bool, [&str; 2]),
        (program, args): (&Path, &[OsString]),
        log: &Path,
    ) -> std::io::Result<()> {
        let server = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
        std::fs::write(self.own.join("resolv.conf"), resolver(&server))?;
        let passed: Vec<(String, String)> = std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect();
        let ipv6 = Path::new("/proc/net/if_inet6").exists();
        command.args(entry).arg(self.pasta).args(pasta(root, ipv6, &outward(&passed, &[]))).arg("--");
        self.in_a_root_of_its_own(command, &refusing(), log, (program, args))
    }

    /// As `raise`, for a program that needs no network: it has none of its own, only a root, and prints where `command`
    /// does.
    pub(crate) fn close(
        &self,
        command: &mut Command,
        entry: [&str; 2],
        program: (&Path, &[OsString]),
    ) -> std::io::Result<()> {
        command.args(entry);
        self.in_a_root_of_its_own(command, "", Path::new(""), program)
    }

    fn in_a_root_of_its_own(
        &self,
        command: &mut Command,
        refusing: &str,
        log: &Path,
        (program, args): (&Path, &[OsString]),
    ) -> std::io::Result<()> {
        std::fs::write(self.own.join("reads"), self.mounts_read(program))?;
        std::fs::write(self.own.join("writes"), self.mounts_written())?;
        std::fs::write(self.own.join("blank"), "{}\n")?;
        let path =
            std::env::var("PATH").map_or_else(|_| PROGRAMS.to_owned(), |own| format!("{own}:{PROGRAMS}"));
        command
            .env("PATH", path)
            .args(["sh", "-c", SCRIPT, "weft-wall", refusing])
            .args([self.own.path(), self.tmp, self.cwd, log])
            .arg(program)
            .args(args);
        Ok(())
    }

    /// The mounts of the program's root that it only reads, as `wall.sh` reads them.
    fn mounts_read(&self, program: &Path) -> Vec<u8> {
        let folder = |path: &&Path| path.symlink_metadata().is_ok_and(|found| found.is_dir());
        let certificates =
            super::environment().find(|(name, _)| *name == "SSL_CERT_DIR").map(|(_, dir)| PathBuf::from(dir));
        // A program named by its path is found there, with what it brings.
        let beside = program.parent().filter(|dir| dir.is_absolute());
        let mut lines = Vec::new();
        for path in SERVERS.iter().map(Path::new).filter(folder) {
            self.mount(&mut lines, path, path, FOLDER);
        }
        for path in certificates.as_deref().filter(|dir| dir.is_dir()).into_iter().chain(beside) {
            self.mount(&mut lines, path, path, FOLDER);
        }
        self.reads.iter().for_each(|path| self.mount(&mut lines, path, path, FOLDER));
        let blank = self.own.join("blank");
        self.blank.iter().for_each(|path| self.mount(&mut lines, &blank, path, FILE));
        if Path::new(WEFTS).is_dir() {
            self.mount(&mut lines, Path::new("tmpfs"), Path::new(WEFTS), "ro");
        }
        lines
    }

    /// The others, made after them.
    fn mounts_written(&self) -> Vec<u8> {
        let mut lines = Vec::new();
        for device in DEVICES.iter().map(Path::new).filter(|device| device.exists()) {
            self.mount(&mut lines, device, device, FILE);
        }
        let proc = Path::new("/proc");
        self.mount(&mut lines, proc, proc, FOLDER);
        self.writes.iter().for_each(|path| self.mount(&mut lines, path, path, FOLDER));
        lines
    }

    /// Adds to `lines` the one (fstab(5)) that mounts `what` at `at` in the program's root.
    fn mount(&self, lines: &mut Vec<u8>, what: &Path, at: &Path, options: &str) {
        let kind = if what.is_absolute() { " none " } else { " tmpfs " };
        let at = self.own.join("root").join(at.strip_prefix("/").unwrap_or(at));
        written(lines, what);
        lines.push(b' ');
        written(lines, &at);
        lines.extend_from_slice(kind.as_bytes());
        lines.extend_from_slice(options.as_bytes());
        lines.extend_from_slice(b" 0 0\n");
    }

    /// Whether the wall stood, and so whether what the command says is the program's.
    pub(crate) fn stood(&self) -> bool {
        std::fs::metadata(self.own.join(UP)).is_ok_and(|up| up.len() > 0)
    }
}

/// Adds `path` to `lines` as fstab(5) reads it: what would end or change the line as its number.
fn written(lines: &mut Vec<u8>, path: &Path) {
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b' ' | b'\t' | b'\n' | b'\\' | b'#' => {
                lines.extend_from_slice(format!("\\{byte:03o}").as_bytes());
            }
            byte => lines.push(*byte),
        }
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
