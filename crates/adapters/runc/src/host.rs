//! What the server offers a container, looked at once when the runtime starts: whether the agent is root
//! (limits need it), who it is otherwise (a rootless container maps its root to that user), whether the kernel
//! counts swap (so the memory limit covers it), and the system's own folders and files a container sees.

use std::path::{Path, PathBuf};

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
    /// each is made in a user namespace of the agent's own user, isolated but not limited.
    pub(crate) root: bool,
    pub(crate) uid: u32,
    pub(crate) gid: u32,
    /// The kernel counts swap per cgroup, so the memory limit can cover it.
    pub(crate) swap: bool,
    pub(crate) layout: Vec<Layout>,
    /// The entries of `ETC` this server has.
    pub(crate) etc: Vec<PathBuf>,
    /// How many files the agent may have open at most (its hard limit): a container is given as many, up to a
    /// cap, since not even root may raise its own.
    pub(crate) open_files: Option<u64>,
}

impl Host {
    pub(crate) fn probe() -> Self {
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
        Self {
            root: uid == Some(0),
            uid: uid.unwrap_or(65534),
            gid: gid.unwrap_or(65534),
            swap: swap(),
            layout,
            etc,
            open_files: open_files(&limits),
        }
    }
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
    fn shows_containers_nothing_of_etc_that_holds_a_secret() {
        for secret in ["/etc/weft", "/etc/shadow", "/etc/ssh", "/etc/ssl/private", "/etc/sudoers"] {
            assert!(
                !ETC.iter().any(|seen| seen.starts_with(secret) || secret.starts_with(&format!("{seen}/")))
            );
        }
        assert!(!ETC.contains(&"/etc"), "the whole of /etc is never shown");
    }
}
