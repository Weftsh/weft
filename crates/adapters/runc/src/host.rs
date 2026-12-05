//! What the server offers a container, looked at once when the runtime starts: whether the agent is root, who it
//! is otherwise (a rootless container maps its root to that user) and the cgroup it was handed to hold containers
//! to their limits in (`delegation`), whether the kernel counts swap (so the memory limit covers it), and the
//! system's own folders and files a container sees.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::delegation;

/// The system's folders a container sees read-only: its programs and their libraries. On a merged-`/usr`
/// system most of them are links into `/usr`, made the same way inside.
pub(crate) const SYSTEM: [&str; 7] = ["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/libx32"];

/// What a container sees of `/etc`, read-only: how names and users resolve, the time zone, the dynamic
/// linker's cache and the certificate authorities. Never the rest: `/etc/weft` holds the agent's token, and
/// `/etc/shadow` and SSH's keys are no app's business.
pub(crate) const ETC: [&str; 18] = [
    "/etc/resolv.conf",
    "/etc/hosts",
    "/etc/hostname",
    "/etc/nsswitch.conf",
    "/etc/host.conf",
    "/etc/gai.conf",
    "/etc/passwd",
    "/etc/group",
    "/etc/localtime",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/alternatives",
    "/etc/ssl/certs",
    "/etc/ssl/openssl.cnf",
    "/etc/ca-certificates",
    "/etc/pki/tls/certs",
    "/etc/pki/ca-trust",
];

/// The language runtimes an app runs on, looked for as the agent finds them (its `PATH`): one installed outside
/// the system's folders (`/opt/node22`, nvm's, Bun's) is shown to the container read-only, its `bin` first on
/// the app's `PATH`, so an app runs on the runtime its build used.
const RUNTIMES: [&str; 3] = ["node", "bun", "deno"];

/// What a container gets of the agent's own environment: its locale, and how the server reaches the internet.
pub(crate) const PASSED: [&str; 10] = [
    "LANG",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
];
/// Of those, the ones naming a certificate file the container is shown.
pub(crate) const CERTIFICATE_FILES: [&str; 2] = ["SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"];

/// The agent's own values of `PASSED`, and the certificate files they name, which a container is shown.
pub(crate) fn passed() -> (Vec<(String, String)>, Vec<PathBuf>) {
    let passed: Vec<(String, String)> =
        PASSED.iter().filter_map(|key| Some(((*key).to_owned(), std::env::var(key).ok()?))).collect();
    let certificates: BTreeSet<PathBuf> = passed
        .iter()
        .filter(|(key, _)| CERTIFICATE_FILES.contains(&key.as_str()))
        .map(|(_, value)| PathBuf::from(value))
        .filter(|path| path.is_absolute() && path.is_file())
        .collect();
    (passed, certificates.into_iter().collect())
}

/// One of `SYSTEM` as this server has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Layout {
    /// A real folder, bound read-only.
    Folder(PathBuf),
    /// A link (`/lib` to `usr/lib`), made the same in the container's root.
    Link { name: PathBuf, target: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Host {
    /// The agent runs as root: containers are made with limits and run apps as an unprivileged user. Otherwise
    /// each is made in a user namespace of the agent's own user, held to its limits in `delegated`.
    pub(crate) root: bool,
    pub(crate) uid: u32,
    pub(crate) gid: u32,
    /// The cgroup an agent that is not root was handed by systemd, which its containers' cgroups are made in, or
    /// why it has none (`delegation::base`).
    pub(crate) delegated: Result<String, String>,
    /// The kernel counts swap per cgroup, so the memory limit can cover it.
    pub(crate) swap: bool,
    pub(crate) layout: Vec<Layout>,
    /// The entries of `ETC` this server has.
    pub(crate) etc: Vec<PathBuf>,
    /// How many files the agent may have open at most (its hard limit): a container is given as many, up to a
    /// cap, since not even root may raise its own.
    pub(crate) open_files: Option<u64>,
    /// Where the `RUNTIMES` outside the system's folders are installed.
    pub(crate) tools: Vec<PathBuf>,
}

impl Host {
    /// What this server offers; `private` is the agent's own data, which no runtime's folder may hold.
    pub(crate) fn probe(private: &Path) -> Self {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let uid = effective(&status, "Uid:");
        let gid = effective(&status, "Gid:");
        let layout = SYSTEM
            .iter()
            .map(Path::new)
            .filter_map(|path| match std::fs::read_link(path) {
                Ok(target) => Some(Layout::Link { name: path.to_path_buf(), target }),
                Err(_) if path.is_dir() => Some(Layout::Folder(path.to_path_buf())),
                Err(_) => None,
            })
            .collect();
        let etc = ETC.iter().map(PathBuf::from).filter(|path| path.exists()).collect();
        let limits = std::fs::read_to_string("/proc/self/limits").unwrap_or_default();
        let root = uid == Some(0);
        let delegated = if root {
            Err("the agent is root".to_owned())
        } else {
            let own = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
            delegation::base(Path::new(delegation::ROOT), &own, uid.unwrap_or(65534))
        };
        Self {
            root,
            uid: uid.unwrap_or(65534),
            gid: gid.unwrap_or(65534),
            delegated,
            swap: swap(),
            layout,
            etc,
            open_files: open_files(&limits),
            tools: tools(&std::env::var("PATH").unwrap_or_default(), private),
        }
    }
}

impl Host {
    /// The links of a merged-`/usr` system (`/bin` to `usr/bin`), made the same in a container's root.
    pub(crate) fn link(&self, rootfs: &Path) -> std::io::Result<()> {
        for layout in &self.layout {
            if let Layout::Link { name, target } = layout {
                let name = name.strip_prefix("/").unwrap_or(name);
                std::os::unix::fs::symlink(target, rootfs.join(name))?;
            }
        }
        Ok(())
    }
}

/// Where each of `RUNTIMES` that `path` finds first is installed, when that is outside the system's folders.
fn tools(path: &str, private: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for program in RUNTIMES {
        let first =
            path.split(':').map(|dir| Path::new(dir).join(program)).find(|candidate| candidate.is_file());
        let prefix = first.and_then(|p| p.canonicalize().ok()).and_then(|p| prefix(&p, private));
        if let Some(prefix) = prefix.filter(|p| !found.contains(p)) {
            found.push(prefix);
        }
    }
    found
}

/// The folder a runtime's program is installed in (`/opt/node22` for `/opt/node22/bin/node`), unless it is one
/// the container must not see: a system folder (shown already), the root, a home folder itself, or one holding
/// the agent's data or `/etc/weft`.
fn prefix(program: &Path, private: &Path) -> Option<PathBuf> {
    let dir = program.parent()?;
    let prefix = if dir.file_name().is_some_and(|name| name == "bin") { dir.parent()? } else { dir };
    let system = SYSTEM.iter().any(|folder| prefix.starts_with(folder)) || prefix.starts_with("/etc");
    let home = prefix == Path::new("/root") || prefix.parent() == Some(Path::new("/home"));
    let holds = private.starts_with(prefix) || Path::new("/etc/weft").starts_with(prefix);
    (prefix.components().count() > 1 && !system && !home && !holds).then(|| prefix.to_path_buf())
}

/// The effective id on a `Uid:` or `Gid:` line of `/proc/self/status` (real, effective, saved, filesystem).
fn effective(status: &str, field: &str) -> Option<u32> {
    let line = status.lines().find(|line| line.starts_with(field))?;
    line.split_whitespace().nth(2)?.parse().ok()
}

/// The hard limit on open files in `/proc/self/limits`, where `unlimited` counts as none at all.
fn open_files(limits: &str) -> Option<u64> {
    let line = limits.lines().find(|line| line.starts_with("Max open files"))?;
    let hard = line.trim_start_matches("Max open files").split_whitespace().nth(1)?;
    Some(hard.parse().unwrap_or(u64::MAX))
}

/// Whether cgroups count swap: cgroup v1's `memory.memsw.*`, or cgroup v2's `memory.swap.max` in any group.
fn swap() -> bool {
    let root = Path::new("/sys/fs/cgroup");
    if root.join("memory/memory.memsw.limit_in_bytes").exists() {
        return true;
    }
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| entry.path().join("memory.swap.max").exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_effective_ids_from_procs_status() {
        let status = "Name:\tweft-agent\nUid:\t1000\t0\t0\t0\nGid:\t1000\t998\t998\t998\n";
        assert_eq!(effective(status, "Uid:"), Some(0));
        assert_eq!(effective(status, "Gid:"), Some(998));
        assert_eq!(effective("Name:\tx\n", "Uid:"), None);
    }

    #[test]
    fn reads_the_hard_limit_on_open_files() {
        let limits = "Limit                     Soft Limit           Hard Limit           Units\n\
                      Max processes             63432                63432                processes\n\
                      Max open files            1024                 524288               files\n";
        assert_eq!(open_files(limits), Some(524_288));
        assert_eq!(
            open_files("Max open files            unlimited            unlimited            files"),
            Some(u64::MAX)
        );
        assert_eq!(open_files(""), None);
    }

    #[test]
    fn shows_a_runtime_installed_outside_the_system_by_its_install_folder() {
        let data = Path::new("/var/lib/weft/containers");
        let found = |program: &str| prefix(Path::new(program), data);
        assert_eq!(found("/opt/node22/bin/node"), Some(PathBuf::from("/opt/node22")));
        let nvm = "/home/deploy/.nvm/versions/node/v22.11.0/bin/node";
        assert_eq!(found(nvm), Some(PathBuf::from("/home/deploy/.nvm/versions/node/v22.11.0")));
        assert_eq!(found("/root/.bun/bin/bun"), Some(PathBuf::from("/root/.bun")));
        assert_eq!(found("/usr/bin/node"), None, "the system's own is shown already");
        assert_eq!(found("/usr/local/bin/node"), None);
        assert_eq!(found("/root/bin/node"), None, "never a home folder itself");
        assert_eq!(found("/home/deploy/node"), None);
        assert_eq!(found("/bin/node"), None);
        assert_eq!(found("/node"), None, "never the root");
        assert_eq!(found("/var/lib/node"), None, "never a folder holding the agent's data");
        assert_eq!(found("/etc/node/bin/node"), None);
    }

    #[test]
    fn shows_containers_nothing_of_etc_that_holds_a_secret() {
        for secret in ["/etc/weft", "/etc/shadow", "/etc/ssh", "/etc/ssl/private", "/etc/sudoers"] {
            assert!(
                !ETC.iter().any(|seen| seen.starts_with(secret) || secret.starts_with(&format!("{seen}/")))
            );
        }
        assert!(!ETC.contains(&"/etc"), "the whole of /etc is never shown");
    }
}
