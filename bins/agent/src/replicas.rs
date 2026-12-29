//! Replicas of each app's web process on this server (decision 0035), as `specs/tla/Replicas.tla` holds them:
//! how many, from the load the router reports (`<data>/load.json`), each app's target learnt from how its
//! replicas answered (decision 0170); and how one leaves without dropping a
//! request: unpublished first, then stopped once the router reports a generation of the upstreams without it
//! and nothing in flight there (or after `DRAIN_LIMIT`). One of a revision production or a preview serves is
//! retired only while another healthy one of that revision is loaded by the router: never the last. One of a
//! revision nothing routes to any more stays published until the router says it has let go of it too: its
//! table no longer names it, and no request matched to it is still on its way.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use weft_contracts::{RouteEnvironment, RouterLoad, RoutingTable, Upstreams};
use weft_domain::{AppLimits, EnvTarget, Learnt, Timestamp, fewer_would_do, replicas_for};

use super::Apps;
use super::limits::limits_by;
use super::turns::Look;

/// How long a replica being retired may keep requests in flight before it is stopped all the same.
const DRAIN_LIMIT: Duration = Duration::from_secs(30);
/// A load report older than this is not believed: the router may be down, and nothing is scaled on it.
const FRESH_LOAD: Duration = Duration::from_secs(15);

/// How many replicas an app runs, and since when fewer would have done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ReplicaState {
    pub(crate) count: u32,
    /// When load fell low enough for one fewer, in milliseconds since the epoch.
    #[serde(default)]
    pub(crate) calm_since: Option<u64>,
    /// The load wanted more replicas than this server's memory fits.
    #[serde(default)]
    pub(crate) short_of_room: bool,
    /// What the app's answers taught: its calm speed, and how many in flight one replica takes.
    #[serde(default)]
    pub(crate) learnt: Learnt,
}

/// A replica unpublished and on its way out.
#[derive(Debug, Clone)]
pub(crate) struct Retiring {
    address: String,
    /// The generation of the upstreams written without it.
    generation: u64,
    since: Timestamp,
}

impl Apps {
    /// The router's newest report, unless it is missing or stale.
    pub(crate) fn read_load(&self) -> Option<RouterLoad> {
        let bytes = std::fs::read(self.data_dir.join("load.json")).ok()?;
        let load: RouterLoad = serde_json::from_slice(&bytes).ok()?;
        let age = self.clock.now().since(Timestamp::from_millis(load.at));
        (age <= FRESH_LOAD).then_some(load)
    }

    /// How many replicas of `project`'s `revision` to run.
    pub(crate) fn replicas_of(&self, project: &str, revision: &str) -> u32 {
        let key = Upstreams::key(project, revision);
        self.replica_states().get(&key).map_or(1, |state| state.count.max(1))
    }

    /// How many replicas the revision a new build replaces runs: the one `project` serves in the same environment; one
    /// when there is none. A build that runs as production's is none a preview's build replaces, also where a preview's
    /// address serves it.
    pub(crate) fn replicas_of_live(
        &self,
        table: Option<&RoutingTable>,
        project: &str,
        production: bool,
    ) -> u32 {
        let wanted = if production { RouteEnvironment::Production } else { RouteEnvironment::Preview };
        let live = table.and_then(|table| {
            table
                .every_route()
                .filter(|r| r.project == project && r.environment == wanted)
                .find(|r| production || !table.runs_as_production(project, &r.revision).unwrap_or(false))
        });
        live.map_or(1, |route| self.replicas_of(&route.project, &route.revision))
    }

    /// Sets each routed app's replicas from the load the router saw; apps no longer routed are forgotten, but for the
    /// revision being built, which keeps those it was launched with.
    pub(crate) fn scale(&self, table: &RoutingTable, web_apps: &BTreeSet<String>, load: Option<&RouterLoad>) {
        self.scale_within(available_memory_mb(), table, web_apps, load);
    }

    /// `scale` on a server with `free_mb` of memory free; where that is not known, load alone decides.
    fn scale_within(
        &self,
        free_mb: Option<u64>,
        table: &RoutingTable,
        web_apps: &BTreeSet<String>,
        load: Option<&RouterLoad>,
    ) {
        let now = self.clock.now();
        let mut states = self.replica_states();
        states.retain(|key, _| web_apps.contains(key) || self.builds(key));
        let Some(load) = load else { return };
        for key in web_apps {
            let state =
                states.entry(key.clone()).or_insert(ReplicaState { count: 1, ..ReplicaState::default() });
            let peak = load.peaks.get(key).copied().unwrap_or(0);
            state.learnt = state.learnt.learn(load.answers.get(key).copied(), state.count);
            let target = state.learnt.target();
            let need = needed_mb(table, key);
            // From what is free now, at every turn anew: replicas that use less than their figure leave room for more.
            let fits = free_mb.map_or(u32::MAX, |mb| {
                state.count.saturating_add(u32::try_from(mb / need).unwrap_or(u32::MAX))
            });
            if !fewer_would_do(state.count, peak, target) {
                state.calm_since = None;
            } else if state.calm_since.is_none() {
                state.calm_since = Some(now.as_millis());
            }
            let calm_for =
                state.calm_since.map_or(Duration::ZERO, |since| now.since(Timestamp::from_millis(since)));
            let decision = replicas_for(state.count, peak, target, calm_for, fits);
            if decision.replicas < state.count {
                // One fewer a calm stretch: the next one waits for a calm of its own.
                state.calm_since = Some(now.as_millis());
            }
            state.count = decision.replicas;
            state.short_of_room = decision.short_of_room;
        }
        drop(states);
        self.remember();
    }

    /// Takes a process out of service: a web replica is unpublished now and stopped once drained; anything else
    /// is to be stopped at once, which it answers. The last healthy replica of a routed revision stays until another
    /// is loaded, and a revision no longer routed stays published while the router may still send to it.
    pub(crate) fn retire(&self, id: &str, routed: &BTreeSet<String>, load: Option<&RouterLoad>) -> bool {
        if self.retiring_now().contains_key(id) {
            return false;
        }
        let Some((key, port)) = self.listening().get(id).cloned() else { return true };
        if routed.contains(&key) && !self.another_loaded(id, &key, load) {
            return false;
        }
        if !routed.contains(&key) && load.is_some_and(|load| load.routed.contains(&key)) {
            return false;
        }
        self.listening().remove(id);
        let generation = match self.write_upstreams() {
            Ok(generation) => generation,
            Err(error) => {
                tracing::error!(%error, "could not take a process from the router, so it is not stopped");
                return false;
            }
        };
        let since = self.clock.now();
        self.retiring_now()
            .insert(id.to_owned(), Retiring { address: format!("127.0.0.1:{port}"), generation, since });
        false
    }

    /// The replicas being retired that the router has let go of, or that have had long enough: to be stopped.
    pub(super) fn drained(&self, load: Option<&RouterLoad>, look: &Look<'_>) -> Vec<String> {
        let now = self.clock.now();
        self.retiring_now()
            .iter()
            .filter(|(id, _)| !look.leaves(id))
            .filter(|(_, r)| {
                let drained = load.is_some_and(|load| {
                    load.generation >= r.generation
                        && load.in_flight.get(&r.address).copied().unwrap_or(0) == 0
                });
                drained || now.since(r.since) >= DRAIN_LIMIT
            })
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Whether another healthy replica of `key` is in what the router has loaded.
    fn another_loaded(&self, id: &str, key: &str, load: Option<&RouterLoad>) -> bool {
        let loaded = load.map_or(0, |load| load.generation);
        let published = self.published_at();
        self.listening().iter().any(|(other, (other_key, _))| {
            other != id && other_key == key && published.get(other).copied().unwrap_or(0) <= loaded
        })
    }
}

/// The memory one more replica of the app `key` needs: what `table` has it held to (decision 0257), never 0.
fn needed_mb(table: &RoutingTable, key: &str) -> u64 {
    let limits = key.split_once('/').map(|(project, revision)| limits_by(table, project, revision));
    limits.unwrap_or(AppLimits::for_environment(EnvTarget::Preview)).memory_mb
}

/// Memory free for more replicas, as Linux counts it (`MemAvailable`); unknown elsewhere.
fn available_memory_mb() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = meminfo.lines().find(|line| line.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

/// What these maps hold, by process id: the generation each web replica was first published in.
pub(crate) type Published = BTreeMap<String, u64>;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use weft_adapter_fakes::{ManualClock, MemoryRuntime};
    use weft_testkit::TempDir;

    use super::*;

    /// Apps on a server with two replicas of `prj_1/rev_1` listening and published.
    fn two_replicas(data: &TempDir) -> Apps {
        let clock = Box::new(ManualClock::at(1_000));
        let apps =
            Apps::new(data.path().to_path_buf(), Box::new(MemoryRuntime::default()), DRAIN_LIMIT, clock);
        let key = Upstreams::key("prj_1", "rev_1");
        apps.listening().insert("prj_1.rev_1.web".to_owned(), (key.clone(), 3001));
        apps.listening().insert("prj_1.rev_1.web-2".to_owned(), (key, 3002));
        apps.write_upstreams().unwrap();
        apps
    }

    fn published(data: &TempDir) -> Vec<String> {
        let bytes = std::fs::read(data.path().join("upstreams.json")).unwrap();
        let upstreams: Upstreams = serde_json::from_slice(&bytes).unwrap();
        upstreams.upstreams.get("prj_1/rev_1").cloned().unwrap_or_default()
    }

    #[test]
    fn keeps_a_revision_no_longer_routed_published_while_the_router_may_still_send_to_it() {
        let data = TempDir::new("agent-replicas-routed");
        let apps = two_replicas(&data);
        let nothing_routed = BTreeSet::new();
        // The router has not read the new table yet, or a request matched to the old revision is on its way.
        let load = RouterLoad {
            generation: 1,
            routed: BTreeSet::from(["prj_1/rev_1".to_owned()]),
            ..RouterLoad::default()
        };
        apps.retire("prj_1.rev_1.web", &nothing_routed, Some(&load));
        assert_eq!(published(&data).len(), 2, "unpublished while the router may still send to it");
        assert!(apps.retiring_now().is_empty());
        // Once the router says it has let go, it is unpublished and drains.
        let load = RouterLoad { generation: 1, ..RouterLoad::default() };
        apps.retire("prj_1.rev_1.web", &nothing_routed, Some(&load));
        assert_eq!(published(&data), ["127.0.0.1:3002"]);
        assert!(apps.retiring_now().contains_key("prj_1.rev_1.web"));
    }

    #[test]
    fn never_unpublishes_the_last_healthy_replica_of_a_routed_revision() {
        let data = TempDir::new("agent-replicas-last");
        let apps = two_replicas(&data);
        let routed = BTreeSet::from(["prj_1/rev_1".to_owned()]);
        let load = RouterLoad { generation: u64::MAX, ..RouterLoad::default() };
        apps.retire("prj_1.rev_1.web", &routed, Some(&load));
        apps.retire("prj_1.rev_1.web-2", &routed, Some(&load));
        assert_eq!(published(&data), ["127.0.0.1:3002"], "scaled in to one, and no further");
    }

    /// A report of `peak` in flight at once for `prj_1/rev_1`, and its replicas' answers.
    fn answered(peak: u32, answered: u64, median_ms: u64, busiest_replica: u32) -> RouterLoad {
        let key = Upstreams::key("prj_1", "rev_1");
        let answers = weft_domain::Answers { answered, median_us: median_ms * 1_000, busiest_replica };
        RouterLoad {
            peaks: BTreeMap::from([(key.clone(), peak)]),
            answers: BTreeMap::from([(key, answers)]),
            ..RouterLoad::default()
        }
    }

    /// The replicas of an app, and whether it is short of room, after a load that asks for eight on a server with
    /// `free_mb` free, when its route says `memory_mb`.
    fn under_load(free_mb: Option<u64>, environment: &str, memory_mb: Option<u64>) -> (u32, bool) {
        let data = TempDir::new("agent-replicas-memory");
        let clock = Box::new(ManualClock::at(1_000));
        let apps =
            Apps::new(data.path().to_path_buf(), Box::new(MemoryRuntime::default()), DRAIN_LIMIT, clock);
        let mut route = serde_json::json!({
            "host": "shop.example.test", "project": "prj_1", "revision": "rev_1", "environment": environment,
        });
        if let Some(memory_mb) = memory_mb {
            route["memory_mb"] = memory_mb.into();
        }
        let table = serde_json::from_value(serde_json::json!({ "routes": [route] })).unwrap();
        let key = Upstreams::key("prj_1", "rev_1");
        let load = RouterLoad { peaks: BTreeMap::from([(key.clone(), 64)]), ..RouterLoad::default() };
        apps.scale_within(free_mb, &table, &BTreeSet::from([key.clone()]), Some(&load));
        let state = apps.replica_states()[&key];
        (state.count, state.short_of_room)
    }

    #[test]
    fn a_busy_app_gets_as_many_more_replicas_as_its_own_memory_figure_fits() {
        for environment in ["production", "preview"] {
            assert_eq!(under_load(Some(300), environment, Some(128)), (3, true), "two more of 128 MB");
            assert_eq!(under_load(Some(300), environment, Some(512)), (1, true), "no more of 512 MB");
        }
    }

    #[test]
    fn an_app_told_no_memory_figure_or_0_is_reckoned_as_every_app_of_its_environment() {
        for nothing in [None, Some(0)] {
            assert_eq!(under_load(Some(300), "production", nothing), (1, true), "{nothing:?}: 512 MB");
            assert_eq!(under_load(Some(300), "preview", nothing), (2, true), "{nothing:?}: 256 MB");
        }
    }

    #[test]
    fn a_previews_new_build_does_not_take_the_replicas_of_a_build_production_left_in_a_rollback() {
        let data = TempDir::new("agent-replicas-rolled-back");
        let apps = two_replicas(&data);
        for (revision, count) in [("rev_0", 2), ("rev_1", 3), ("rev_2", 1)] {
            let state = ReplicaState { count, ..ReplicaState::default() };
            apps.replica_states().insert(Upstreams::key("prj_1", revision), state);
        }
        let route = |revision: &str, environment: &str, runs_as_production: bool| {
            serde_json::json!({ "host": format!("{revision}.example.test"), "project": "prj_1",
                "revision": revision, "environment": environment, "runs_as_production": runs_as_production })
        };
        let (newest, production) = (route("rev_1", "preview", true), route("rev_0", "production", false));
        let idea = route("rev_2", "preview", false);
        for routes in [vec![&newest, &idea, &production], vec![&newest, &production]] {
            let table = serde_json::from_value(serde_json::json!({ "routes": routes })).unwrap();
            assert_eq!(apps.replicas_of_live(Some(&table), "prj_1", false), 1, "{routes:?}");
            assert_eq!(apps.replicas_of_live(Some(&table), "prj_1", true), 2, "production's own route");
        }
    }

    #[test]
    fn load_alone_decides_where_the_servers_free_memory_is_not_known() {
        assert_eq!(under_load(None, "production", Some(65_536)), (weft_domain::MOST_REPLICAS, false));
    }

    #[test]
    fn a_replica_answering_slower_with_four_waiting_gets_another_and_remembers_why() {
        let data = TempDir::new("agent-replicas-learn");
        let clock = Box::new(ManualClock::at(1_000));
        let apps =
            Apps::new(data.path().to_path_buf(), Box::new(MemoryRuntime::default()), DRAIN_LIMIT, clock);
        let web = BTreeSet::from([Upstreams::key("prj_1", "rev_1")]);
        let table = RoutingTable::default();
        apps.scale(&table, &web, Some(&answered(1, 10, 100, 1)));
        apps.scale(&table, &web, Some(&answered(4, 12, 90, 4)));
        assert_eq!(apps.replicas_of("prj_1", "rev_1"), 1, "four in flight answering as fast: one takes them");
        apps.scale(&table, &web, Some(&answered(4, 20, 400, 4)));
        assert_eq!(apps.replicas_of("prj_1", "rev_1"), 2, "answering four times slower, it takes three");
        let state = apps.replica_states()["prj_1/rev_1"];
        let kept: ReplicaState = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(kept.learnt.target(), 3, "what it learnt is kept with its count");
        let before: ReplicaState = serde_json::from_str(r#"{"count":2}"#).unwrap();
        assert_eq!(
            before.learnt.target(),
            weft_domain::TARGET_IN_FLIGHT,
            "a state kept before learns afresh"
        );
    }
}
