//! `over-memory.feature`: an app the kernel stops for going over its memory says so in its log. A scenario's apps are
//! plain processes, held to nothing, so the steps stop one as the kernel would and count it in a stand-in for its
//! cgroup; `crates/adapters/runc` reads real ones.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cucumber::{given, then, when};
use weft_domain::{AppLimits, TeamId};
use weft_ports::{Clock, HeldTo, MemoryStops, ProcessSpec};

use crate::world::Weft;

/// What was counted of each process since it started.
#[derive(Debug, Clone, Default)]
pub(crate) struct Memory(Arc<Mutex<Counted>>);

#[derive(Debug, Default)]
struct Counted {
    of: BTreeMap<String, MemoryStops>,
    /// What each process is held to.
    limits: BTreeMap<String, AppLimits>,
    /// The memory a scenario says a process uses without its file cache, in MB.
    used: BTreeMap<String, u64>,
    /// Whether each process goes over its memory as it starts.
    at_start: bool,
}

impl Memory {
    pub(super) fn started(&self, spec: &ProcessSpec) {
        let mut counted = self.counted();
        let stops = u64::from(counted.at_start);
        let stops = MemoryStops { stopped: stops, at_limit: stops, limit_mb: spec.limits.memory_mb };
        counted.of.insert(spec.id.clone(), stops);
        counted.limits.insert(spec.id.clone(), spec.limits);
    }

    /// Process `id` is held to `limits` from now on, in place.
    pub(super) fn limited(&self, id: &str, limits: AppLimits) {
        self.counted().limits.insert(id.to_owned(), limits);
    }

    pub(super) fn stops(&self, id: &str) -> Option<MemoryStops> {
        self.counted().of.get(id).copied()
    }

    /// What process `id` is held to and uses, once a scenario says what it uses.
    pub(super) fn held_to(&self, id: &str) -> Option<HeldTo> {
        let counted = self.counted();
        Some(HeldTo { limits: *counted.limits.get(id)?, used_mb: *counted.used.get(id)? })
    }

    /// Has every process of the deployment `revision` use `used_mb`.
    pub(super) fn uses(&self, revision: &str, used_mb: u64) {
        let mut counted = self.counted();
        let its: Vec<String> =
            counted.limits.keys().filter(|id| id.split('.').nth(1) == Some(revision)).cloned().collect();
        assert!(!its.is_empty(), "no process of {revision} was started");
        counted.used.extend(its.into_iter().map(|id| (id, used_mb)));
    }

    fn counted(&self) -> MutexGuard<'_, Counted> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Stops every process of the project's, as the kernel does one that took more than it may.
#[when(regex = r"^(\S+)'s app takes more memory than it may$")]
async fn the_app_takes_too_much(world: &mut Weft, project: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), &project).await.unwrap();
    let died = super::uptime::kill_all_of(
        &project.id,
        world.agent_data.as_ref().expect("no server is connected").path(),
    );
    world.died.extend(died);
    for stops in world.memory.counted().of.values_mut() {
        stops.stopped += 1;
        stops.at_limit += 1;
    }
}

#[given("each app takes more memory than it may as it starts")]
fn each_app_takes_too_much_as_it_starts(world: &mut Weft) {
    world.memory.counted().at_start = true;
}

/// As its server said, by the server's own clock.
#[then(regex = r"^the deployment of (\S+) went over its (\d+) MB of memory once, just now$")]
fn went_over_once(world: &mut Weft, branch: String, limit_mb: u64) {
    let now = world.server_clock.as_ref().expect("no server is connected").now().as_millis();
    let said = serde_json::json!({"last": now, "limit_mb": limit_mb, "times": 1});
    assert_eq!(super::app_states::deployment(world, &branch)["app"]["over_memory"], said);
}
