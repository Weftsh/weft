//! An image app's container (decision 0077). Its root is the image's own filesystem, the revision's copy, which
//! it may change (its replicas share it, as other apps' replicas share their build) with a `/tmp` of its own in
//! memory; it runs the image's entrypoint and command directly (an image may have no shell), with the image's
//! variables, then the project's, in the image's working directory. It joins the namespaces made for it before it
//! is (`isolation::for_app`): a network of its own, as every container has (decision 0166), so the router reaches it
//! on the server's loopback, on the port Weft gave it, forwarded to the port it listens on inside; and pasta's user
//! namespace, whose root is the user the app runs as on the server, never root, who owns every file of the image.
//!
//! Its output is runc's own, which runc hands the process as its stdio: the image's programs are all it has, so
//! no wrapper of the server's opens the output file inside. It is never snapshotted (it runs in pasta's user
//! namespace, and runc snapshots no process in a user namespace it did not make), so nothing inside needs to see
//! that file.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde_json::{Value, json};
use weft_domain::ImageConfig;
use weft_folders::{Folder, folder_in_root};
use weft_ports::{ImageProcess, ProcessSpec};

use crate::config::{self, Common, Launch, MARK};
use crate::host::Host;
use crate::runtime::RuncRuntime;

const PATH: &str = ImageConfig::PATH;

/// The file in an image app's bundle that marks its container as one, which is never snapshotted.
pub(crate) const IMAGE: &str = "image";

/// Why an app from a Dockerfile is not started under gVisor (decision 0107): runsc cannot join the namespaces pasta
/// makes for its network of its own.
pub(crate) const UNDER_GVISOR: &str = "an app from a Dockerfile does not run under gVisor yet: WEFT_RUNTIME=containers runs it in runc (decision 0107)";

/// The container's `config.json`, joining the namespaces made for it (`launch.network`).
pub(crate) fn config(launch: &Launch<'_>, image: &ImageProcess) -> Value {
    let common = Common { user: (0, 0), ..launch.common() };
    let args = json!(image.config.args());
    // The port it listens on inside, as `PORT` says to every app.
    let port = image.config.port().to_string();
    let last = [("PORT", port.as_str()), (MARK, &launch.spec.id)];
    let env = env(&[("PATH", PATH), ("HOME", "/root")], &image.config, &launch.spec.env, &last);
    let cwd = Path::new(image.config.working_dir());
    // Not the server's system folders, `/etc` files or runtimes: the image has its own.
    let mut mounts = config::own_mounts(&common, None);
    // Its calls to its team's other apps and its services name them in a file of the agent's (decisions 0167, 2051),
    // over the image's own; not where its own port 80 is the image's and it has no service, where every name would
    // reach the app itself.
    if crate::isolation::calls_out(launch.spec) {
        mounts.extend(crate::names::hosts(&common));
    }
    if let Some(sys) = mounts.iter_mut().find(|m| m.get("destination") == Some(&json!("/sys"))) {
        set(sys, "options", json!(["rbind", "nosuid", "noexec", "nodev", "ro"]));
    }
    let mut document =
        config::document(&common, config::process(&common, args, env, cwd), &image.rootfs, mounts, None);
    may_change_its_root(&mut document);
    if let Some(process) = document.get_mut("process").and_then(Value::as_object_mut) {
        // runc would set it from outside once the process is in a user namespace, which takes every capability for
        // one root does not own: it inherits runc's (`open_files`).
        process.remove("rlimits");
    }
    if let Some(linux) = document.get_mut("linux") {
        // Root inside is the app's user on the server, and root of nothing there: a port below 1024 (nginx's 80) is
        // the app's to listen on in its own network.
        set(linux, "sysctl", json!({"net.ipv4.ip_unprivileged_port_start": "0"}));
    }
    document
}

/// Lets the container of `document` write to its root: an image's filesystem, a copy of its own.
pub(crate) fn may_change_its_root(document: &mut Value) {
    if let Some(root) = document.get_mut("root") {
        set(root, "readonly", json!(false));
    }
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

/// An image app's filesystem, readied to run (`prepare`), and its bundle marked as an image app's; nothing for any
/// other app.
pub(crate) fn ready(runtime: &RuncRuntime, spec: &ProcessSpec) -> std::io::Result<()> {
    let Some(image) = &spec.image else { return Ok(()) };
    if runtime.oci.engine.gvisor() {
        return Err(std::io::Error::other(UNDER_GVISOR));
    }
    prepare(&image.rootfs, on_server(&runtime.host, runtime.user_for(spec)), runtime.host.root)?;
    std::fs::write(runtime.bundle(&spec.id).join(IMAGE), "")
}

/// Who the app is on the server, and so who owns its namespaces and files: where the agent is root, the user it
/// runs the build's apps as (never root); otherwise the agent's own user.
pub(crate) fn on_server(host: &Host, user: (u32, u32)) -> (u32, u32) {
    if host.root { user } else { (host.uid, host.gid) }
}

/// `own`, then the image's variables, then the project's (`given`), then `last`, each over those before it. None of the
/// agent's own settings: as with Docker, the image is the app's whole world, and a proxy on the server's loopback is
/// out of its reach.
pub(crate) fn env(
    own: &[(&str, &str)],
    image: &ImageConfig,
    given: &[(String, String)],
    last: &[(&str, &str)],
) -> Vec<String> {
    let mut all: Vec<(String, String)> = Vec::new();
    let mut set = |key: &str, value: &str| {
        all.retain(|(k, _)| k != key);
        all.push((key.to_owned(), value.to_owned()));
    };
    own.iter().for_each(|(key, value)| set(key, value));
    image.env.iter().chain(given).for_each(|(key, value)| set(key, value));
    last.iter().for_each(|(key, value)| set(key, value));
    all.into_iter().map(|(k, v)| format!("{k}={v}")).collect()
}

/// Readies the image's filesystem to run: the files Docker gives every container (`/etc/hosts`, `/etc/hostname`,
/// `/etc/resolv.conf`), and, where the agent is root, every file handed to the user the app runs as.
pub(crate) fn prepare(rootfs: &Path, user: (u32, u32), root: bool) -> std::io::Result<()> {
    if root {
        reachable(rootfs, user)?;
    }
    given_its_files(rootfs, user, root).map(drop)
}

/// The same, for a container whose engine reaches the filesystem as root (a service's, `services`): its `/etc`.
pub(crate) fn given_its_files(rootfs: &Path, user: (u32, u32), root: bool) -> std::io::Result<Folder> {
    if root {
        // Handed over before (a restart of the same revision), its top is the app's user's, and nothing is done.
        Folder::open(rootfs)?.give(user)?;
    }
    // The image's own `etc` may be a link: found as the app would find it, and never out of the image.
    let etc = folder_in_root(rootfs, "etc").map_err(|error| {
        std::io::Error::new(error.kind(), format!("the image's /etc is not a folder in the image: {error}"))
    })?;
    let files = [
        ("hosts", "127.0.0.1\tlocalhost weft\n::1\tlocalhost ip6-localhost ip6-loopback\n".to_owned()),
        ("hostname", "weft\n".to_owned()),
        ("resolv.conf", format!("nameserver {}\n", crate::isolation::DNS)),
    ];
    for (name, text) in files {
        // Written beside it and renamed over it: a link the image made (`resolv.conf` to a resolver it does not
        // run) is replaced, not followed, and replicas starting at once never see it missing.
        etc.write_for(name, text.as_bytes(), root.then_some(user))?;
    }
    Ok(etc)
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

#[cfg(test)]
#[path = "image_tests.rs"]
pub(crate) mod tests;
