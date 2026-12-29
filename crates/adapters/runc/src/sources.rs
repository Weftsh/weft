//! Where a container's build and toolchain folders are mounted from when not from the paths its spec names (decision
//! 0132): the runtime service's own pins of the folders it checked, so a container is given the folder the service
//! found, whatever is done to the agent's paths after. The container still sees each where it would: the build at the
//! path its spec names and at `/weft/build` (decision 0156), the toolchain at its paths. A service's folders are
//! pinned the same way (decision 2051): its image's filesystem, its data and its dumps.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};

use serde_json::{Value, json};
use weft_ports::{ProcessSpec, ServiceProcess};

use crate::RuncRuntime;
use crate::seen;

/// What the runtime service pinned a container's folders to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pinned {
    App(Sources),
    Service(ServiceSources),
}

/// What an app's folders are mounted from: its build's, each of its toolchain's in order, and its hosts file's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sources {
    pub(crate) build: PathBuf,
    pub(crate) toolchain: Vec<PathBuf>,
    pub(crate) hosts: Option<PathBuf>,
}

/// What a service's container is made from: its root, with its data folder and the folder for its dumps mounted in it,
/// and those two by themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServiceSources {
    pub(crate) rootfs: PathBuf,
    pub(crate) data: PathBuf,
    pub(crate) dumps: PathBuf,
}

impl RuncRuntime {
    pub(crate) fn sources(&self) -> MutexGuard<'_, BTreeMap<String, Pinned>> {
        self.sources.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Mounts what `id`'s next container is made with from `pinned`.
    pub(crate) fn pin(&self, id: &str, pinned: Pinned) {
        self.sources().insert(id.to_owned(), pinned);
    }

    pub(crate) fn unpin(&self, id: &str) -> Option<Pinned> {
        self.sources().remove(id)
    }

    /// Where `spec`'s build is on the server: its pin, or the path it names.
    pub(crate) fn build_of(&self, spec: &ProcessSpec) -> PathBuf {
        match self.sources().get(&spec.id) {
            Some(Pinned::App(sources)) => sources.build.clone(),
            _ => spec.build.clone(),
        }
    }

    /// The service `spec` is, each folder of it where it is on the server: its pin, or the path it names.
    pub(crate) fn service_of(&self, spec: &ProcessSpec) -> Option<ServiceProcess> {
        let mut service = spec.service.clone()?;
        if let Some(Pinned::Service(pinned)) = self.sources().get(&spec.id) {
            service.rootfs.clone_from(&pinned.rootfs);
            service.data.on_server.clone_from(&pinned.data);
            service.dumps.on_server.clone_from(&pinned.dumps);
        }
        Some(service)
    }

    /// `config` with each folder `spec`'s pin names mounted from it, or not at all where it is mounted already.
    pub(crate) fn pinned(&self, spec: &ProcessSpec, mut config: Value) -> Value {
        match self.sources().get(&spec.id) {
            Some(Pinned::App(sources)) => apply(&mut config, spec, sources),
            Some(Pinned::Service(sources)) => leave_out(&mut config, sources),
            None => {}
        }
        config
    }
}

/// Leaves to runc no mount of a folder that `Pins::mount_service` put in the service's root.
fn leave_out(config: &mut Value, sources: &ServiceSources) {
    if let Some(mounts) = config.get_mut("mounts").and_then(Value::as_array_mut) {
        mounts
            .retain(|mount| ![&sources.data, &sources.dumps].iter().any(|pin| mount["source"] == json!(pin)));
    }
}

/// Mounts each folder `sources` pins from its pin, at the path the container sees it at.
pub(crate) fn apply(config: &mut Value, spec: &ProcessSpec, sources: &Sources) {
    let Some(mounts) = config.get_mut("mounts").and_then(Value::as_array_mut) else { return };
    for mount in mounts {
        let Some(destination) = mount.get("destination").and_then(Value::as_str).map(PathBuf::from) else {
            continue;
        };
        // The build is shown at the server's path and at the one every container sees it at (decision 0156).
        let pin = if destination == spec.build || destination == Path::new(seen::BUILD) {
            Some(&sources.build)
        } else if destination == Path::new(crate::names::HOSTS) {
            sources.hosts.as_ref()
        } else {
            spec.toolchain
                .iter()
                .position(|folder| *folder == destination)
                .and_then(|i| sources.toolchain.get(i))
        };
        if let Some(pin) = pin {
            mount["source"] = json!(pin);
        }
    }
}
