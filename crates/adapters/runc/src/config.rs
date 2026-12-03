//! The OCI configuration (`config.json`) of one app process's container. Its root is an empty folder, read-only:
//! what the container sees is only what is put there.
//!
//! - The system's programs and libraries (`host::SYSTEM`), a few files of `/etc` (`host::ETC`), and the folder
//!   of a language runtime installed elsewhere (`/opt/node22`), read-only.
//! - Its own build, read-write, at the path it has on the server, so a revision runs where it was built.
//! - A fresh `/tmp` (its `HOME` too), `/proc` of its own processes, and `/sys` read-only.
//!
//! Not the agent's data (other revisions, their variables, the agent's socket), not `/etc/weft` (the agent's
//! token), not the server's other processes. No capabilities and no new privileges; its own process, IPC, host
//! name, mount and cgroup namespaces; the server's network, since the router reaches it on its `PORT` on the
//! loopback. With a cgroup, it is held to its `AppLimits`.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use weft_domain::AppLimits;
use weft_ports::ProcessSpec;

use crate::host::{Host, Layout};

/// Set in every container's environment, as the process runtime does.
pub(crate) const MARK: &str = "WEFT_PROCESS";

/// Where a container sees its own output file, which the agent reads as its log.
pub(crate) const OUTPUT: &str = "/run/weft/output";

/// The container's first process: runs the app's command (`$1`) and passes `TERM` on to it, which a first
/// process in a namespace would otherwise not get (the kernel ignores signals it has no handler for). Errors
/// join the output in one stream, in order, written to the output file as the container sees it, so a
/// checkpoint finds every file the app has open inside the container.
const WRAPPER: &str = "exec >>/run/weft/output 2>&1
trap 'kill -TERM \"$app\" 2>/dev/null' TERM INT
sh -c \"$1\" &
app=$!
wait \"$app\"
status=$?
while kill -0 \"$app\" 2>/dev/null; do wait \"$app\"; status=$?; done
exit \"$status\"";

const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// A CPU limit's accounting period, in microseconds.
const PERIOD: u64 = 100_000;
/// The most files a container may have open at once.
const OPEN_FILES: u64 = 65_536;
/// Who an app runs as when its build belongs to root: nobody.
pub(crate) const NOBODY: (u32, u32) = (65_534, 65_534);

/// One container to make.
pub(crate) struct Launch<'a> {
    pub(crate) spec: &'a ProcessSpec,
    pub(crate) host: &'a Host,
    /// Where its limits live (`<parent>/<id>`), when the runtime holds limits.
    pub(crate) cgroup: Option<String>,
    /// Who it runs as inside: for a rootful container the build's owner (never root), for a rootless one the
    /// namespace's root, which is the agent's own user.
    pub(crate) user: (u32, u32),
    /// The agent's own locale, proxy and certificate settings, passed on.
    pub(crate) passed: &'a [(String, String)],
    /// Certificate files those settings name, shown read-only.
    pub(crate) certificates: &'a [PathBuf],
    /// Its output file on the server, shown to it at `OUTPUT`.
    pub(crate) output: &'a Path,
    /// The file CRIU reads its options from when the container is snapshotted or restored (`snapshot`).
    pub(crate) criu: &'a Path,
}

pub(crate) fn config(launch: &Launch<'_>, rootfs: &Path) -> Value {
    let Launch { spec, host, .. } = launch;
    let mut namespaces = vec![json!({"type": "pid"}), json!({"type": "ipc"}), json!({"type": "uts"})];
    namespaces.extend([json!({"type": "mount"}), json!({"type": "cgroup"})]);
    let mut linux = Map::new();
    linux.insert(
        "maskedPaths".to_owned(),
        json!([
            "/proc/acpi",
            "/proc/asound",
            "/proc/kcore",
            "/proc/keys",
            "/proc/latency_stats",
            "/proc/timer_list",
            "/proc/timer_stats",
            "/proc/sched_debug",
            "/proc/scsi",
            "/sys/firmware"
        ]),
    );
    linux.insert(
        "readonlyPaths".to_owned(),
        json!(["/proc/bus", "/proc/fs", "/proc/irq", "/proc/sys", "/proc/sysrq-trigger"]),
    );
    if !host.root {
        let map = |id: u32| json!([{"containerID": 0, "hostID": id, "size": 1}]);
        namespaces.push(json!({"type": "user"}));
        linux.insert("uidMappings".to_owned(), map(host.uid));
        linux.insert("gidMappings".to_owned(), map(host.gid));
    }
    linux.insert("namespaces".to_owned(), Value::Array(namespaces));
    // Its mounts share nothing with the server's: on a host whose mounts are shared (systemd's), runc's default
    // leaves each a replica of one outside the container, which CRIU cannot save.
    linux.insert("rootfsPropagation".to_owned(), json!("rprivate"));
    linux.insert("seccomp".to_owned(), seccomp());
    if let Some(cgroup) = &launch.cgroup {
        linux.insert("cgroupsPath".to_owned(), json!(cgroup));
        linux.insert("resources".to_owned(), resources(spec.limits, host.swap));
    }
    let mut process = Map::new();
    process.insert("terminal".to_owned(), json!(false));
    process.insert("user".to_owned(), json!({"uid": launch.user.0, "gid": launch.user.1}));
    process.insert("args".to_owned(), json!(["sh", "-c", WRAPPER, "weft-app", spec.command]));
    process.insert("env".to_owned(), json!(env(spec, host, launch.passed)));
    process.insert("cwd".to_owned(), json!(spec.dir));
    let none: [&str; 0] = [];
    process.insert(
        "capabilities".to_owned(),
        json!({"bounding": none, "effective": none, "permitted": none, "inheritable": none, "ambient": none}),
    );
    process.insert("noNewPrivileges".to_owned(), json!(true));
    if let Some(open) = host.open_files.map(|hard| hard.min(OPEN_FILES)) {
        process.insert("rlimits".to_owned(), json!([{"type": "RLIMIT_NOFILE", "hard": open, "soft": open}]));
    }
    json!({
        "ociVersion": "1.0.2",
        "process": process,
        "root": {"path": rootfs, "readonly": true},
        "hostname": "weft",
        "mounts": mounts(launch),
        "linux": linux,
        "annotations": {"org.criu.config": launch.criu},
    })
}

/// What a container was started as (its command, folders and variables), as a hash that stays the same across
/// builds of the agent: FNV-1a, 64 bits. Its limits are not in it: they change in place.
pub(crate) fn fingerprint(spec: &ProcessSpec) -> String {
    let mut env = spec.env.clone();
    env.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let folders = [spec.dir.to_string_lossy().into_owned(), spec.build.to_string_lossy().into_owned()];
    let parts = [spec.command.clone()]
        .into_iter()
        .chain(folders)
        .chain(env.into_iter().map(|(k, v)| format!("{k}={v}")));
    for part in parts {
        for byte in part.bytes().chain([0]) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// What the app may use, as runc reads it (and `runc update` changes it).
pub(crate) fn resources(limits: AppLimits, swap: bool) -> Value {
    let bytes = limits.memory_mb.saturating_mul(1024 * 1024);
    // Memory and swap together, where the kernel counts swap: none beyond the limit.
    let memory = if swap { json!({"limit": bytes, "swap": bytes}) } else { json!({"limit": bytes}) };
    json!({
        "devices": [{"allow": false, "access": "rwm"}],
        "memory": memory,
        "cpu": {"quota": quota(limits), "period": PERIOD},
        "pids": {"limit": limits.pids},
    })
}

/// `runc update`'s flags for new limits.
pub(crate) fn update_flags(limits: AppLimits, swap: bool) -> Vec<String> {
    let bytes = limits.memory_mb.saturating_mul(1024 * 1024).to_string();
    let mut flags = vec!["--memory".to_owned(), bytes.clone()];
    if swap {
        flags.extend(["--memory-swap".to_owned(), bytes]);
    }
    flags.extend(["--cpu-quota".to_owned(), quota(limits).to_string()]);
    flags.extend(["--cpu-period".to_owned(), PERIOD.to_string()]);
    flags.extend(["--pids-limit".to_owned(), limits.pids.to_string()]);
    flags
}

fn quota(limits: AppLimits) -> u64 {
    u64::from(limits.cpu_millis) * PERIOD / 1000
}

/// What the app may not ask the kernel for: io_uring, a large part of the kernel's attack surface that Docker's
/// default profile denies too, and which CRIU cannot save. Node's libuv opens a ring whatever `UV_USE_IO_URING`
/// says, and goes on without one when the kernel answers that it has none (`ENOSYS`), as this does.
fn seccomp() -> Value {
    const ENOSYS: u32 = 38;
    json!({
        "defaultAction": "SCMP_ACT_ALLOW",
        "syscalls": [{
            "names": ["io_uring_setup", "io_uring_enter", "io_uring_register"],
            "action": "SCMP_ACT_ERRNO",
            "errnoRet": ENOSYS
        }]
    })
}

fn env(spec: &ProcessSpec, host: &Host, passed: &[(String, String)]) -> Vec<String> {
    let tools = host.tools.iter().map(|tool| format!("{}:", tool.join("bin").display()));
    let path = format!("PATH={}{PATH}", tools.collect::<String>());
    let own = [path, "HOME=/tmp".to_owned(), "TMPDIR=/tmp".to_owned()].into_iter();
    let passed = passed.iter().map(|(k, v)| format!("{k}={v}"));
    let given = spec.env.iter().map(|(k, v)| format!("{k}={v}"));
    own.chain(passed).chain(given).chain([format!("{MARK}={}", spec.id)]).collect()
}

fn mounts(launch: &Launch<'_>) -> Vec<Value> {
    // Without what the server mounts under it (configfs, debugfs, ...), which CRIU cannot all save; a container
    // in a user namespace must take them too, since the kernel will not show a folder without what covers it.
    let sys = if launch.host.root { "bind" } else { "rbind" };
    let read_only = |path: &Path| json!({"destination": path, "type": "bind", "source": path, "options": ["rbind", "ro", "nosuid", "nodev"]});
    let mut all = vec![
        json!({"destination": "/proc", "type": "proc", "source": "proc"}),
        json!({"destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "strictatime", "mode=755", "size=65536k"]}),
        json!({"destination": "/dev/pts", "type": "devpts", "source": "devpts", "options": ["nosuid", "noexec", "newinstance", "ptmxmode=0666", "mode=0620"]}),
        json!({"destination": "/dev/shm", "type": "tmpfs", "source": "shm", "options": ["nosuid", "noexec", "nodev", "mode=1777", "size=65536k"]}),
        json!({"destination": "/dev/mqueue", "type": "mqueue", "source": "mqueue", "options": ["nosuid", "noexec", "nodev"]}),
        json!({"destination": "/sys", "type": "bind", "source": "/sys", "options": [sys, "nosuid", "noexec", "nodev", "ro"]}),
        json!({"destination": "/sys/fs/cgroup", "type": "cgroup", "source": "cgroup", "options": ["nosuid", "noexec", "nodev", "relatime", "ro"]}),
        json!({"destination": "/tmp", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "nodev", "mode=1777"]}),
    ];
    for layout in &launch.host.layout {
        if let Layout::Folder(path) = layout {
            all.push(read_only(path));
        }
    }
    all.extend(launch.host.etc.iter().map(|path| read_only(path)));
    all.extend(launch.host.tools.iter().map(|path| read_only(path)));
    all.extend(launch.certificates.iter().map(|path| read_only(path)));
    all.push(json!({"destination": OUTPUT, "type": "bind", "source": launch.output, "options": ["bind", "rw", "nosuid", "nodev", "noexec"]}));
    // Last, so it sits over a `/tmp` it may be in.
    let build = &launch.spec.build;
    all.push(json!({"destination": build, "type": "bind", "source": build, "options": ["rbind", "rw", "nosuid", "nodev"]}));
    all
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
