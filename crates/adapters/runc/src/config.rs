//! The OCI configuration (`config.json`) of one app process's container. Its root is an empty folder, read-only:
//! what the container sees is only what is put there.
//!
//! - The system's programs and libraries (`host::SYSTEM`), a few files of `/etc` (`host::ETC`), and the folder
//!   of a language runtime installed elsewhere (`/opt/node22`), read-only.
//! - Its own build, read-write, at `/weft/build` (decision 0156), where it was built, and at the path it has on the
//!   server, where a revision built before it was may have written down that it is.
//! - A fresh `/tmp` (its `HOME` too), `/proc` of its own processes, and `/sys` read-only.
//!
//! Not the agent's data (other revisions, their variables, the agent's socket), not `/etc/weft` (the agent's
//! token), not the server's other processes. No capabilities and no new privileges; its own process, IPC, host
//! name, mount and cgroup namespaces; and a network of its own (`isolation`), which the router reaches on its `PORT`
//! on the server's loopback, and which reaches nothing else there. With a cgroup, it is held to its `AppLimits`.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use weft_domain::AppLimits;
use weft_ports::ProcessSpec;

use crate::host::{Host, Layout};
use crate::isolation::Joined;
use crate::seen;

/// Set in every container's environment, as the process runtime does.
pub(crate) const MARK: &str = "WEFT_PROCESS";

/// Where a container sees its own output file, which the agent reads as its log.
pub(crate) const OUTPUT: &str = "/run/weft/output";

/// The container's first process: runs the app's command (`$1`) and passes `TERM` on to it, which a first
/// process in a namespace would otherwise not get (the kernel ignores signals it has no handler for). Errors
/// join the output in one stream, in order: under runc, written to the output file as the container sees it
/// (`REOPEN`), so a checkpoint finds every file the app has open inside the container; under gVisor, which takes
/// no checkpoint of an app on the server's network and gives that file to root as it starts, on the output runsc
/// hands it.
const WRAPPER: &str = "trap 'kill -TERM \"$app\" 2>/dev/null' TERM INT
sh -c \"$1\" &
app=$!
wait \"$app\"
status=$?
while kill -0 \"$app\" 2>/dev/null; do wait \"$app\"; status=$?; done
exit \"$status\"";
const REOPEN: &str = "exec >>/run/weft/output 2>&1\n";

pub(crate) const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";
/// A CPU limit's accounting period, in microseconds.
pub(crate) const PERIOD: u64 = 100_000;
/// The most files a container may have open at once.
pub(crate) const OPEN_FILES: u64 = 65_536;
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
    /// Made by gVisor's runsc (decision 0107), which makes the user namespace of a rootless container itself.
    pub(crate) gvisor: bool,
    /// The network made for it, which it joins (`isolation`).
    pub(crate) network: Option<&'a Joined>,
}

impl Launch<'_> {
    pub(crate) fn common(&self) -> Common<'_> {
        Common {
            host: self.host,
            cgroup: self.cgroup.as_deref(),
            limits: self.spec.limits,
            user: self.user,
            passed: self.passed,
            certificates: self.certificates,
            toolchain: &self.spec.toolchain,
            gvisor: self.gvisor,
            network: self.network,
            hosts: self.spec.calls.as_ref().map(|calls| calls.hosts.as_path()),
        }
    }
}

/// What every container is made with, an app's (`Launch`) or a build's (`builds`).
pub(crate) struct Common<'a> {
    pub(crate) host: &'a Host,
    /// Where its limits live, when the runtime holds limits.
    pub(crate) cgroup: Option<&'a str>,
    pub(crate) limits: AppLimits,
    pub(crate) user: (u32, u32),
    pub(crate) passed: &'a [(String, String)],
    pub(crate) certificates: &'a [PathBuf],
    /// The runtime Weft provided (decision 0090): its folders read-only, their `bin`s first on its `PATH`.
    pub(crate) toolchain: &'a [PathBuf],
    /// Made by gVisor's runsc (decision 0107).
    pub(crate) gvisor: bool,
    /// The network made for it, which it joins (`isolation`): none only where a test leaves it out.
    pub(crate) network: Option<&'a Joined>,
    /// The file it is shown as `/etc/hosts` in place of the server's: an app's that calls its team's others by name
    /// (decision 0167).
    pub(crate) hosts: Option<&'a Path>,
}

pub(crate) fn config(launch: &Launch<'_>, rootfs: &Path) -> Value {
    let Launch { spec, .. } = launch;
    let common = launch.common();
    let given: Vec<(String, String)> =
        spec.env.iter().map(|(name, value)| (name.clone(), seen::named(&spec.build, value))).collect();
    let mut env = env(&common, &given);
    env.push(format!("{MARK}={}", spec.id));
    let wrapper = if launch.gvisor { WRAPPER.to_owned() } else { format!("{REOPEN}{WRAPPER}") };
    let args = json!(["sh", "-c", wrapper, "weft-app", spec.command]);
    let mut mounts = mounts(&common, None);
    if !launch.gvisor {
        mounts.push(json!({"destination": OUTPUT, "type": "bind", "source": launch.output, "options": ["bind", "rw", "nosuid", "nodev", "noexec"]}));
    }
    // Last, so they sit over a `/tmp` it may be in.
    mounts.push(writable(&spec.build));
    mounts.push(at_build(&spec.build));
    let annotations = json!({"org.criu.config": launch.criu});
    let dir = seen::inside(&spec.build, &spec.dir);
    document(&common, process(&common, args, env, &dir), rootfs, mounts, Some(annotations))
}

/// A container's whole `config.json`, from what it runs (`process`) and what it sees (`mounts`).
pub(crate) fn document(
    common: &Common<'_>,
    process: Map<String, Value>,
    rootfs: &Path,
    mounts: Vec<Value>,
    annotations: Option<Value>,
) -> Value {
    let mut document = Map::new();
    document.insert("ociVersion".to_owned(), json!("1.0.2"));
    document.insert("process".to_owned(), Value::Object(process));
    document.insert("root".to_owned(), json!({"path": rootfs, "readonly": true}));
    document.insert("hostname".to_owned(), json!("weft"));
    document.insert("mounts".to_owned(), Value::Array(mounts));
    document.insert("linux".to_owned(), Value::Object(linux(common)));
    if let Some(annotations) = annotations {
        document.insert("annotations".to_owned(), annotations);
    }
    Value::Object(document)
}

fn linux(common: &Common<'_>) -> Map<String, Value> {
    let host = common.host;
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
    // runsc, rootless, makes a user namespace of its own, and cannot start in one a config names.
    if !host.root && !common.gvisor {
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
    if let Some(cgroup) = common.cgroup {
        linux.insert("cgroupsPath".to_owned(), json!(cgroup));
        linux.insert("resources".to_owned(), resources(common.limits, host.swap));
    }
    if let Some(joined) = common.network {
        crate::isolation::join(&mut linux, joined);
    }
    linux
}

/// What a container runs, as whom, and with what: no capabilities and no new privileges, whoever it is.
pub(crate) fn process(common: &Common<'_>, args: Value, env: Vec<String>, cwd: &Path) -> Map<String, Value> {
    let mut process = Map::new();
    process.insert("terminal".to_owned(), json!(false));
    process.insert("user".to_owned(), json!({"uid": common.user.0, "gid": common.user.1}));
    process.insert("args".to_owned(), args);
    process.insert("env".to_owned(), Value::Array(env.into_iter().map(Value::String).collect()));
    process.insert("cwd".to_owned(), json!(cwd));
    let none: [&str; 0] = [];
    process.insert(
        "capabilities".to_owned(),
        json!({"bounding": none, "effective": none, "permitted": none, "inheritable": none, "ambient": none}),
    );
    process.insert("noNewPrivileges".to_owned(), json!(true));
    if let Some(open) = common.host.open_files.map(|hard| hard.min(OPEN_FILES)) {
        process.insert("rlimits".to_owned(), json!([{"type": "RLIMIT_NOFILE", "hard": open, "soft": open}]));
    }
    process
}

/// What a container was started as (its command, folders and variables), as a hash that stays the same across
/// builds of the agent: FNV-1a, 64 bits. Its limits are not in it: they change in place.
pub(crate) fn fingerprint(spec: &ProcessSpec) -> String {
    let mut env = spec.env.clone();
    env.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let folders = [spec.dir.to_string_lossy().into_owned(), spec.build.to_string_lossy().into_owned()];
    // Which `/etc/hosts` it is shown, a mount a snapshot holds it to; not its caller port, which is outside it.
    let hosts = spec.calls.iter().map(|calls| format!("hosts={}", calls.hosts.display()));
    // An image app runs its image, not its command: what it runs and where it listens are in the image.
    let image = spec.image.iter().map(|image| {
        let config = serde_json::to_string(&image.config).unwrap_or_default();
        format!("{}\n{}\n{config}", image.rootfs.display(), image.port)
    });
    let parts = [spec.command.clone()]
        .into_iter()
        .chain(folders)
        .chain(env.into_iter().map(|(k, v)| format!("{k}={v}")))
        .chain(image)
        .chain(hosts);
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

pub(crate) fn quota(limits: AppLimits) -> u64 {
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

/// Its variables: the toolchain's folders, then the runtimes' the server has, first on its `PATH`, `/tmp` its home,
/// the agent's passed settings, then the ones it was given.
pub(crate) fn env(common: &Common<'_>, given: &[(String, String)]) -> Vec<String> {
    let folders = common.toolchain.iter().chain(&common.host.tools);
    let tools = folders.map(|tool| format!("{}:", tool.join("bin").display()));
    let path = format!("PATH={}{PATH}", tools.collect::<String>());
    let own = [path, "HOME=/tmp".to_owned(), "TMPDIR=/tmp".to_owned()].into_iter();
    let passed =
        crate::isolation::not_proxying_calls(common.passed).into_iter().map(|(k, v)| format!("{k}={v}"));
    own.chain(passed).chain(given.iter().map(|(k, v)| format!("{k}={v}"))).collect()
}

/// A folder of the server's the container may change, at the path it has on the server.
pub(crate) fn writable(path: &Path) -> Value {
    json!({"destination": path, "type": "bind", "source": path, "options": ["rbind", "rw", "nosuid", "nodev"]})
}

/// A build (or a copy of one) the container may change, at the one path every container sees its build at.
pub(crate) fn at_build(source: &Path) -> Value {
    json!({"destination": seen::BUILD, "type": "bind", "source": source, "options": ["rbind", "rw", "nosuid", "nodev"]})
}

/// A folder of programs the container runs, at the path it has on the server, read-only.
pub(crate) fn programs(path: &Path) -> Value {
    json!({"destination": path, "type": "bind", "source": path, "options": ["rbind", "ro", "nosuid", "nodev"]})
}

/// What the container only reads (`/etc`'s files, certificates), at the path it has on the server: read-only and
/// `noexec` too. Where it is made in a user namespace, the kernel refuses a remount that would drop a flag the
/// file's own mount has, and runc before 1.2 asks for only these: Debian 13's `resolv.conf` is on a `noexec` `/run`.
pub(crate) fn read_only(path: &Path) -> Value {
    read_only_at(path, path)
}

/// What the container only reads, as `read_only` shows it, at another path.
pub(crate) fn read_only_at(source: &Path, destination: &Path) -> Value {
    json!({"destination": destination, "type": "bind", "source": source, "options": ["rbind", "ro", "nosuid", "nodev", "noexec"]})
}

/// What every container sees: its own (`own_mounts`), then the system's folders, files of `/etc`, runtimes and
/// certificates read-only.
pub(crate) fn mounts(common: &Common<'_>, tmp: Option<&Path>) -> Vec<Value> {
    let host = common.host;
    let mut all = own_mounts(common, tmp);
    for layout in &host.layout {
        if let Layout::Folder(path) = layout {
            all.push(programs(path));
        }
    }
    let shown_instead =
        |path: &Path| path == Path::new(RESOLVER) || (path == Path::new(HOSTS) && common.hosts.is_some());
    all.extend(host.etc.iter().filter(|path| !shown_instead(path)).map(|path| read_only(path)));
    all.extend(resolver(common));
    all.extend(hosts(common));
    all.extend(host.tools.iter().map(|path| programs(path)));
    all.extend(common.toolchain.iter().map(|path| programs(path)));
    all.extend(common.certificates.iter().map(|path| read_only(path)));
    all
}

/// Where a container reads which name servers to ask.
const RESOLVER: &str = "/etc/resolv.conf";

/// Where a container reads the names it knows without asking a name server.
pub(crate) const HOSTS: &str = "/etc/hosts";

/// What a container that calls its team's other apps by name is shown at `/etc/hosts`, read-only: the agent's file,
/// which it changes in place as the team's projects change (decision 0167).
pub(crate) fn hosts(common: &Common<'_>) -> Option<Value> {
    common.hosts.map(|hosts| read_only_at(hosts, Path::new(HOSTS)))
}

/// What a container is shown at `/etc/resolv.conf`, read-only: the one made for its network, which asks pasta
/// (`isolation::resolver`); the server's own, where it has one, only for a container a test makes without a network.
pub(crate) fn resolver(common: &Common<'_>) -> Option<Value> {
    let server = Path::new(RESOLVER);
    match common.network {
        Some(joined) => Some(read_only_at(&joined.resolver, server)),
        None => server.exists().then(|| read_only(server)),
    }
}

/// What a container has of its own: its `/proc` and `/dev`, the server's `/sys` read-only, and a `/tmp`: a fresh
/// one in memory, or `tmp`, a folder on the server's disk.
pub(crate) fn own_mounts(common: &Common<'_>, tmp: Option<&Path>) -> Vec<Value> {
    let host = common.host;
    // Without what the server mounts under it (configfs, debugfs, ...), which CRIU cannot all save; a container
    // in a user namespace must take them too, since the kernel will not show a folder without what covers it.
    let sys = if host.root { "bind" } else { "rbind" };
    let tmp = tmp.map_or_else(
        || json!({"destination": "/tmp", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "nodev", "mode=1777"]}),
        |folder| json!({"destination": "/tmp", "type": "bind", "source": folder, "options": ["rbind", "rw", "nosuid", "nodev"]}),
    );
    vec![
        json!({"destination": "/proc", "type": "proc", "source": "proc"}),
        json!({"destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "strictatime", "mode=755", "size=65536k"]}),
        json!({"destination": "/dev/pts", "type": "devpts", "source": "devpts", "options": ["nosuid", "noexec", "newinstance", "ptmxmode=0666", "mode=0620"]}),
        json!({"destination": "/dev/shm", "type": "tmpfs", "source": "shm", "options": ["nosuid", "noexec", "nodev", "mode=1777", "size=65536k"]}),
        json!({"destination": "/dev/mqueue", "type": "mqueue", "source": "mqueue", "options": ["nosuid", "noexec", "nodev"]}),
        json!({"destination": "/sys", "type": "bind", "source": "/sys", "options": [sys, "nosuid", "noexec", "nodev", "ro"]}),
        json!({"destination": "/sys/fs/cgroup", "type": "cgroup", "source": "cgroup", "options": ["nosuid", "noexec", "nodev", "relatime", "ro"]}),
        tmp,
    ]
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
