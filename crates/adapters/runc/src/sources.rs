//! Where a container's build and toolchain folders are mounted from when not from the paths its spec names (decision
//! 0132): the runtime service's own pins of the folders it checked, so a container is given the folder the service
//! found, whatever is done to the agent's paths after. The container still sees each where it would: the build at the
//! path its spec names and at `/weft/build` (decision 0156), the toolchain at its paths.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};

use serde_json::{Value, json};
use weft_ports::ProcessSpec;

use crate::RuncRuntime;
use crate::seen;

/// What a container's folders are mounted from: its build's, each of its toolchain's in order, and its hosts file's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sources {
    pub(crate) build: PathBuf,
    pub(crate) toolchain: Vec<PathBuf>,
    pub(crate) hosts: Option<PathBuf>,
}

impl RuncRuntime {
    pub(crate) fn sources(&self) -> MutexGuard<'_, BTreeMap<String, Sources>> {
        self.sources.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Mounts what `id`'s next container is made with from `sources`.
    pub(crate) fn pin(&self, id: &str, sources: Sources) {
        self.sources().insert(id.to_owned(), sources);
    }

    pub(crate) fn unpin(&self, id: &str) -> Option<Sources> {
        self.sources().remove(id)
    }

    /// Where `spec`'s build is on the server: its pin, or the path it names.
    pub(crate) fn build_of(&self, spec: &ProcessSpec) -> PathBuf {
        self.sources().get(&spec.id).map_or_else(|| spec.build.clone(), |pinned| pinned.build.clone())
    }

    /// `config` with each folder `spec`'s pin names mounted from it.
    pub(crate) fn pinned(&self, spec: &ProcessSpec, mut config: Value) -> Value {
        if let Some(sources) = self.sources().get(&spec.id) {
            apply(&mut config, spec, sources);
        }
        config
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
        } else if destination == Path::new(crate::config::HOSTS) {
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
