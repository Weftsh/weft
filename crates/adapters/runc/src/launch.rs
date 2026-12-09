//! Making a container: its bundle (an empty root, its output file, an image app's filesystem), the network made for
//! it (`isolation`), its `config.json`, and runc run on it, detached.

use std::fs::File;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Stdio};

use weft_ports::ProcessSpec;

use crate::config::{self, Launch, NOBODY, fingerprint};
use crate::isolation::{self, Joined};
use crate::runtime::RuncRuntime;
use crate::{held_to, log, network};

impl RuncRuntime {
    /// Makes the container and starts it, detached.
    pub(crate) fn make(&self, spec: &ProcessSpec) -> Result<(), String> {
        let bundle = self.bundle(&spec.id);
        self.prepare(spec)?;
        // Its network, joined to the server's before its container is made to join it, and ended if the container
        // was not started.
        let joined = isolation::for_app(self, spec).inspect_err(|_| network::disconnect(&bundle))?;
        let ran = self.run(spec, &joined);
        if ran.is_err() {
            network::disconnect(&bundle);
        }
        ran?;
        held_to::remember(self, &spec.id, spec.limits)
            .and_then(|()| std::fs::write(self.record(&spec.id), fingerprint(spec)))
            .map_err(|e| e.to_string())
    }

    /// Its bundle's empty root, its output file and, for an image app, its filesystem, ready to run.
    pub(crate) fn prepare(&self, spec: &ProcessSpec) -> Result<(), String> {
        let rootfs = self.bundle(&spec.id).join("rootfs");
        // A network an earlier container under this id kept goes with its bundle, never left running unnamed.
        network::disconnect(&self.bundle(&spec.id));
        std::fs::remove_dir_all(self.bundle(&spec.id))
            .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            .and_then(|()| std::fs::create_dir_all(&rootfs))
            // The container's `/`: one anyone may pass through, whatever the agent's umask made it.
            .and_then(|()| std::fs::set_permissions(&rootfs, std::fs::Permissions::from_mode(0o755)))
            .and_then(|()| self.host.link(&rootfs))
            .and_then(|()| File::create(self.log(&spec.id)).map(drop))
            .and_then(|()| crate::builds::hand_to_its_app(spec, &self.build_of(spec), self.host.root))
            .and_then(|()| crate::image::ready(self, spec))
            .map_err(|e| format!("cannot prepare its container: {e}"))
    }

    /// Writes its `config.json`, joining the network made for it, and has runc run it.
    fn run(&self, spec: &ProcessSpec, joined: &Joined) -> Result<(), String> {
        let log = self
            .write_config(spec, joined)
            // runc gives the container's user its output file (it hands a process its own stdio), which is what
            // lets the wrapper open it again inside, at `OUTPUT`.
            .and_then(|()| File::options().append(true).open(self.log(&spec.id)))
            .map_err(|e| format!("cannot prepare its container: {e}"))?;
        let errors = log.try_clone().map_err(|e| e.to_string())?;
        // Under a umask of 022, whatever the agent's: the folders runc makes for mount points (`/etc`, the
        // build's parents) must be ones the app's user can pass through. An image app inherits its open files'.
        let raise = crate::image::open_files(&self.host, spec).map(|n| format!(" && ulimit -Sn {n}"));
        // nosemgrep: shell-script-built-from-values -- formats only a number, the open files' limit
        let ran = Command::new("sh")
            .args([
                "-c",
                &format!("umask 022{} && exec runc \"$@\"", raise.unwrap_or_default()),
                "runc",
                "--root",
            ])
            .arg(self.dir.join("state"))
            .args(["run", "--detach", "--bundle"])
            .arg(self.bundle(&spec.id))
            .arg(&spec.id)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors)
            .status()
            .map_err(|e| format!("cannot run runc: {e}"))?;
        if !ran.success() {
            drop(self.call(["delete", "--force", &spec.id]));
            let said = log::tail(&self.log(&spec.id));
            return Err(if said.is_empty() { format!("runc exited with {ran}") } else { said });
        }
        Ok(())
    }

    /// Who the container's process runs as inside: for a rootful container the build's owner (never root), for a
    /// rootless one the namespace's root, which is the agent's own user.
    pub(crate) fn user_for(&self, spec: &ProcessSpec) -> (u32, u32) {
        if self.host.root { owner(&self.build_of(spec)) } else { (0, 0) }
    }

    /// Writes the container's `config.json` into its bundle, as `spec` says it runs now, joining the network made for
    /// it.
    pub(crate) fn write_config(&self, spec: &ProcessSpec, joined: &Joined) -> std::io::Result<()> {
        let bundle = self.bundle(&spec.id);
        let user = self.user_for(spec);
        let launch = Launch {
            spec,
            host: &self.host,
            cgroup: self.cgroups.as_ref().ok().map(|parent| format!("{parent}/{}", spec.id)),
            user,
            passed: &self.passed,
            certificates: &self.certificates,
            output: &self.log(&spec.id),
            criu: &bundle.join(crate::snapshot::OPTIONS),
            network: Some(joined),
        };
        let config = match &spec.image {
            Some(image) => crate::image::config(&launch, image),
            None => self.pinned(spec, config::config(&launch, &bundle.join("rootfs"))),
        };
        let json = serde_json::to_vec_pretty(&config)?;
        std::fs::write(bundle.join("config.json"), json)
    }
}

/// Who owns a build: its app runs as them, and never as root.
fn owner(build: &Path) -> (u32, u32) {
    match std::fs::metadata(build) {
        Ok(meta) if meta.uid() != 0 => (meta.uid(), meta.gid()),
        _ => NOBODY,
    }
}
