//! A service of a team's, such as its database (decision 2051): its image run by the runtime that is root, as the
//! ordinary user who owns its data folder on the server (the agent's), and that user inside too: Postgres refuses to
//! run as root, which is how an app's image runs (`image`). So it joins its network alone (`isolation::Joins::Network`),
//! with no capabilities and the seccomp profile every container has. Its root is its image's filesystem, which it may
//! change and which is gone with the next image; what it keeps is in its data folder, which is the server's.

use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use weft_domain::ImageConfig;
use weft_folders::Folder;
use weft_ports::{ProcessSpec, ServiceProcess};

use crate::config::{self, Launch, MARK};
use crate::image;
use crate::runtime::RuncRuntime;

/// How long a service gets to end by itself before it is killed: a database that is killed repairs itself first when
/// it next starts.
const GRACE: Duration = Duration::from_secs(60);

/// What tells a service to end: on `TERM` Postgres waits for every client to leave, on `INT` it sends them away.
const ENDS_ON: &str = "INT";

/// The file in a service's bundle that marks its container as one, for as long as there is a container.
const SERVICE: &str = "service";

/// Why a service is never snapshotted: what it holds in memory belongs with its data as that was then.
pub(crate) const NOT_SNAPSHOTTED: &str = "a service is not snapshotted: its data would go on without it";

/// Its home, and its name where the image has none for its user.
// The `/tmp` in its container, which is its own, never the server's.
// ast-grep-ignore: shared-temp-folder
const HOME: &str = "/tmp";
const NAME: &str = "weft";

/// The most of an image's `/etc/passwd` or `/etc/group` that is read.
const LARGEST: u64 = 1024 * 1024;

/// Whether `runtime` can run a service here, and why not.
pub(crate) fn run_here(runtime: &RuncRuntime) -> Result<(), String> {
    if runtime.oci.engine.gvisor() {
        return Err("a service does not run under gVisor, which runs this server's containers".to_owned());
    }
    if !runtime.host.root {
        return Err(
            "a service runs only where Weft's runtime is root, and here it is an ordinary user".to_owned()
        );
    }
    Ok(())
}

/// Whether `spec` may be started, and why not; every app may. A service needs its folders: without them it would begin
/// anew, or bring back what a delete removed.
pub(crate) fn may_start(runtime: &RuncRuntime, spec: &ProcessSpec) -> Result<(), String> {
    let Some(service) = runtime.service_of(spec) else { return Ok(()) };
    run_here(runtime)?;
    for folder in [&service.data.on_server, &service.dumps.on_server] {
        if !folder.symlink_metadata().is_ok_and(|found| found.is_dir()) {
            return Err(format!("{} is not a folder on this server", folder.display()));
        }
    }
    Ok(())
}

/// Whether the container made from `bundle` is a service's.
pub(crate) fn is_one(bundle: &Path) -> bool {
    bundle.join(SERVICE).exists()
}

/// What tells the service made from `bundle` to end, and how long it then has; none where it is an app.
pub(crate) fn ending(bundle: &Path) -> Option<(&'static str, Duration)> {
    is_one(bundle).then_some((ENDS_ON, GRACE))
}

/// Marks a service's bundle as one, and readies its folders and its image's filesystem for the user it runs as;
/// nothing for an app.
pub(crate) fn ready(runtime: &RuncRuntime, spec: &ProcessSpec) -> std::io::Result<()> {
    let Some(service) = runtime.service_of(spec) else { return Ok(()) };
    std::fs::write(runtime.bundle(&spec.id).join(SERVICE), "")?;
    let user = runtime.user_for(spec);
    if std::fs::symlink_metadata(&service.data.on_server)?.uid() == 0 {
        // Its data last: once that is the user's, both are.
        for folder in [&service.dumps, &service.data] {
            Folder::open(&folder.on_server)?.give(user)?;
        }
    }
    name(&image::given_its_files(&service.rootfs, user, true)?, user)
}

/// Names `user` in the image's `/etc/passwd` and `/etc/group`, each where it names nobody by that number: Postgres
/// starts only as somebody.
fn name(etc: &Folder, user: (u32, u32)) -> std::io::Result<()> {
    let (uid, gid) = user;
    let lines = [
        ("passwd", uid, format!("{NAME}:x:{uid}:{gid}::{HOME}:/bin/sh")),
        ("group", gid, format!("{NAME}:x:{gid}:")),
    ];
    for (file, id, line) in lines {
        let there = match etc.read(file, LARGEST) {
            Ok(there) => String::from_utf8_lossy(&there).into_owned(),
            // None, or a link, which may lead out of the image: it is replaced, never followed.
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidInput) => {
                String::new()
            }
            Err(error) => return Err(error),
        };
        if there.lines().any(|line| line.split(':').nth(2) == Some(id.to_string().as_str())) {
            continue;
        }
        let others = there.lines().filter(|line| line.split(':').next() != Some(NAME));
        let named: String = others.chain([line.as_str()]).map(|line| format!("{line}\n")).collect();
        etc.write_for(file, named.as_bytes(), Some(user))?;
    }
    Ok(())
}

/// The container's `config.json`: the image's own command, in its folder, with its variables and then the service's
/// own (which win), on its filesystem, with the two folders of the server's. Nothing else of the server is shown, and
/// none of the agent's settings passed on.
pub(crate) fn config(launch: &Launch<'_>, service: &ServiceProcess) -> Value {
    let common = launch.common();
    let image = &service.config;
    let own = [("PATH", ImageConfig::PATH), ("HOME", HOME)];
    let env = image::env(&own, image, &launch.spec.env, &[(MARK, &launch.spec.id)]);
    let process = config::process(&common, json!(image.args()), env, Path::new(image.working_dir()));
    let mut mounts = config::own_mounts(&common, None);
    let folders = [&service.data, &service.dumps];
    mounts.extend(folders.map(|folder| config::writable_at(&folder.on_server, &folder.inside)));
    let mut document = config::document(&common, process, &service.rootfs, mounts, None);
    image::may_change_its_root(&mut document);
    document
}

/// What `service` is started as, for `config::fingerprint`.
pub(crate) fn started_as(service: &ServiceProcess) -> String {
    let config = serde_json::to_string(&service.config).unwrap_or_default();
    let folder = |folder: &weft_ports::ServiceFolder| {
        format!("{}\n{}", folder.on_server.display(), folder.inside.display())
    };
    let ServiceProcess { rootfs, port, listens, .. } = service;
    let (data, dumps) = (folder(&service.data), folder(&service.dumps));
    format!("service={}\n{data}\n{dumps}\n{port}\n{listens}\n{config}", rootfs.display())
}

#[cfg(test)]
#[path = "services_tests.rs"]
pub(crate) mod tests;
