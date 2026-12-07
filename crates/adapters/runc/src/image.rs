//! An image app's container (decision 0077). Its root is the image's own filesystem, the revision's copy, which
//! it may change (its replicas share it, as other apps' replicas share their build) with a `/tmp` of its own in
//! memory; it runs the image's entrypoint and command directly (an image may have no shell), with the image's
//! variables, then the project's, in the image's working directory. It joins the namespaces made for it before it
//! is (`network`): a network of its own, which pasta joins to the server's, so the router reaches it on the
//! server's loopback, on the port Weft gave it, forwarded to the port it listens on inside, and nothing else of the
//! server's network is in its reach; and a user namespace whose root is the user the app runs as on the server,
//! never root, who owns every file of the image.
//!
//! Its output is runc's own, which runc hands the process as its stdio: the image's programs are all it has, so
//! no wrapper of the server's opens the output file inside. It is never snapshotted (CRIU would have to save
//! pasta's side of its network), so nothing inside needs to see that file.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde_json::{Value, json};
use weft_domain::ImageConfig;
use weft_ports::{ImageProcess, ProcessSpec};

use crate::config::{self, Common, Launch, MARK};
use crate::host::Host;
use crate::runtime::RuncRuntime;

const PATH: &str = ImageConfig::PATH;

/// Where an image app's DNS queries go inside: pasta answers there with the server's own resolver.
pub(crate) const DNS: &str = "169.254.1.1";

/// Why an app from a Dockerfile is not started under gVisor (decision 0107): runsc cannot join the namespaces pasta
/// makes for its network of its own.
pub(crate) const UNDER_GVISOR: &str = "an app from a Dockerfile does not run under gVisor yet: WEFT_RUNTIME=containers runs it in runc (decision 0107)";

/// The file in an image app's bundle that names the port it listens on inside: what marks its container as one.
pub(crate) const INSIDE: &str = "inside-port";

/// The container's `config.json`, joining the namespaces `holder` holds (`network::connect`).
pub(crate) fn config(launch: &Launch<'_>, image: &ImageProcess, holder: u32) -> Value {
    let common = Common { user: (0, 0), ..launch.common() };
    let args = json!(image.config.args());
    let env = env(&image.config, &launch.spec.env, &launch.spec.id);
    let cwd = Path::new(image.config.working_dir());
    // Not the server's system folders, `/etc` files or runtimes: the image has its own.
    let mut mounts = config::own_mounts(&common, None);
    if let Some(sys) = mounts.iter_mut().find(|m| m.get("destination") == Some(&json!("/sys"))) {
        set(sys, "options", json!(["rbind", "nosuid", "noexec", "nodev", "ro"]));
    }
    let mut document =
        config::document(&common, config::process(&common, args, env, cwd), &image.rootfs, mounts, None);
    if let Some(root) = document.get_mut("root") {
        set(root, "readonly", json!(false));
    }
    if let Some(process) = document.get_mut("process").and_then(Value::as_object_mut) {
        // runc would set it from outside once the process is in a user namespace, which takes every capability for
        // one root does not own: it inherits runc's (`open_files`).
        process.remove("rlimits");
    }
    if let Some(linux) = document.get_mut("linux") {
        isolate(linux, holder);
    }
    document
}

/// The user namespace and the network `holder` holds: root inside is the app's user on the server, and root of
/// nothing there, and a port below 1024 (nginx's 80) is the app's to listen on in its own network.
fn isolate(linux: &mut Value, holder: u32) {
    let mut namespaces: Vec<Value> =
        linux.get("namespaces").and_then(Value::as_array).cloned().unwrap_or_default();
    namespaces.retain(|ns| !matches!(ns.get("type").and_then(Value::as_str), Some("user" | "network")));
    namespaces.extend([
        json!({"type": "user", "path": format!("/proc/{holder}/ns/user")}),
        json!({"type": "network", "path": format!("/proc/{holder}/ns/net")}),
    ]);
    set(linux, "namespaces", Value::Array(namespaces));
    // runc reads the user map from the namespace it joins, where the agent wrote it (`network::maps`).
    if let Some(map) = linux.as_object_mut() {
        map.remove("uidMappings");
        map.remove("gidMappings");
    }
    set(linux, "sysctl", json!({"net.ipv4.ip_unprivileged_port_start": "0"}));
}

/// `key` set in a JSON object; nothing for anything else.
fn set(object: &mut Value, key: &str, value: Value) {
    if let Some(map) = object.as_object_mut() {
        map.insert(key.to_owned(), value);
    }
}

/// The limit on open files an image app inherits from runc, raised for it as far as other apps' is set: to the
/// agent's own hard limit, `OPEN_FILES` at most; none for any other app, whose `config.json` sets it.
pub(crate) fn open_files(host: &Host, spec: &ProcessSpec) -> Option<u64> {
    spec.image.as_ref().and(host.open_files).map(|hard| hard.min(config::OPEN_FILES))
}

/// An image app's filesystem, readied to run (`prepare`); nothing for any other app.
pub(crate) fn ready(runtime: &RuncRuntime, spec: &ProcessSpec) -> std::io::Result<()> {
    let Some(image) = &spec.image else { return Ok(()) };
    prepare(&image.rootfs, on_server(&runtime.host, runtime.user_for(spec)), runtime.host.root)
}

/// An image app's network (`network::connect`), made for its container to join: the pid that holds it; none for
/// any other app.
pub(crate) fn network(runtime: &RuncRuntime, spec: &ProcessSpec) -> Result<Option<u32>, String> {
    let Some(image) = &spec.image else { return Ok(None) };
    if runtime.oci.engine.gvisor() {
        return Err(UNDER_GVISOR.to_owned());
    }
    let user = on_server(&runtime.host, runtime.user_for(spec));
    let ports = (image.port, image.config.port());
    crate::network::connect(&runtime.bundle(&spec.id), user, runtime.host.root, ports).map(Some)
}

/// Who the app is on the server, and so who owns its namespaces and files: where the agent is root, the user it
/// runs the build's apps as (never root); otherwise the agent's own user.
pub(crate) fn on_server(host: &Host, user: (u32, u32)) -> (u32, u32) {
    if host.root { user } else { (host.uid, host.gid) }
}

/// The image's variables, then the project's (which win), then the port it listens on inside, as `PORT` says to
/// every app. None of the agent's own settings: as with Docker, the image is the app's whole world, and a proxy
/// on the server's loopback is out of its reach.
fn env(image: &ImageConfig, given: &[(String, String)], id: &str) -> Vec<String> {
    let mut all: Vec<(String, String)> = Vec::new();
    let mut set = |key: &str, value: &str| {
        all.retain(|(k, _)| k != key);
        all.push((key.to_owned(), value.to_owned()));
    };
    set("PATH", PATH);
    set("HOME", "/root");
    for (key, value) in image.env.iter().chain(given) {
        set(key, value);
    }
    set("PORT", &image.port().to_string());
    set(MARK, id);
    all.into_iter().map(|(k, v)| format!("{k}={v}")).collect()
}

/// Readies the image's filesystem to run: the files Docker gives every container (`/etc/hosts`, `/etc/hostname`,
/// `/etc/resolv.conf`), and, where the agent is root, every file handed to the user the app runs as.
pub(crate) fn prepare(rootfs: &Path, user: (u32, u32), root: bool) -> std::io::Result<()> {
    if root {
        reachable(rootfs, user)?;
        hand_over(rootfs, user)?;
    }
    let etc = rootfs.join("etc");
    std::fs::create_dir_all(&etc)?;
    let files = [
        ("hosts", "127.0.0.1\tlocalhost weft\n::1\tlocalhost ip6-localhost ip6-loopback\n".to_owned()),
        ("hostname", "weft\n".to_owned()),
        ("resolv.conf", format!("nameserver {DNS}\n")),
    ];
    for (name, text) in files {
        // Written beside it and renamed over it: a link the image made (`resolv.conf` to a resolver it does not
        // run) is replaced, not followed, and replicas starting at once never see it missing.
        let fresh = etc.join(format!(".{name}.weft-{}-{}", std::process::id(), unique()));
        std::fs::write(&fresh, text)?;
        if root {
            std::os::unix::fs::lchown(&fresh, Some(user.0), Some(user.1))?;
        }
        std::fs::rename(&fresh, etc.join(name))?;
    }
    Ok(())
}

/// Whether `user` may pass through every folder above `rootfs`, as it must to start from it: in the namespace made
/// for the app it is root of nothing on the server, so where the agent is root its folders are not the app's to
/// pass. Says which is closed to it, where runc would say only "remount-private ... permission denied".
fn reachable(rootfs: &Path, user: (u32, u32)) -> std::io::Result<()> {
    for folder in rootfs.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()) {
        let meta = folder.metadata()?;
        let search = if meta.uid() == user.0 {
            0o100
        } else if meta.gid() == user.1 {
            0o010
        } else {
            0o001
        };
        if meta.mode() & search == 0 {
            let why = format!(
                "{} is closed to the app's user ({}), who passes through it to start from the image's files",
                folder.display(),
                user.0
            );
            return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, why));
        }
    }
    Ok(())
}

/// A number no other call in this process has had.
fn unique() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Every file under `path` owned by `user`, unless its top already is: the image is the app's own.
fn hand_over(path: &Path, user: (u32, u32)) -> std::io::Result<()> {
    let meta = path.symlink_metadata()?;
    if (meta.uid(), meta.gid()) == user {
        // Handed over before (a restart of the same revision): the top is the last thing `walk` changes.
        return Ok(());
    }
    walk(path, user)
}

fn walk(path: &Path, user: (u32, u32)) -> std::io::Result<()> {
    let meta = path.symlink_metadata()?;
    if meta.is_dir() {
        for entry in std::fs::read_dir(path)? {
            walk(&entry?.path(), user)?;
        }
    }
    std::os::unix::fs::lchown(path, Some(user.0), Some(user.1))
}

/// Whether the image app `id` listens on its port inside; `None` for a container that is not an image app's.
pub(crate) fn listening_in(runtime: &RuncRuntime, id: &str) -> Option<bool> {
    let inside = std::fs::read_to_string(runtime.bundle(id).join(INSIDE)).ok()?;
    let port = inside.trim().parse().ok()?;
    // Not running (any more): nothing listens.
    let Some(pid) = first_pid(runtime, id) else { return Some(false) };
    Some(listening(pid, port).unwrap_or(false))
}

/// The container's first process, as runc says it.
pub(crate) fn first_pid(runtime: &RuncRuntime, id: &str) -> Option<u32> {
    let state: Value = serde_json::from_str(&runtime.call(["state", id]).ok()?).ok()?;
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
#[path = "image_tests.rs"]
pub(crate) mod tests;
