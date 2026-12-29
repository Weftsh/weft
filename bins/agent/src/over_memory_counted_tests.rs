//! What is counted of an app that went over its memory (`over_memory_kept`), as its server's turns go.

use weft_domain::OverMemory;

use super::*;

/// What is said of the app to the control plane now: when it last went over, its limit then and how often.
pub(super) fn counted(apps: &Apps) -> Option<(u64, u64, u64)> {
    let said = apps.last_over_memory("prj_1/rev_1", apps.now());
    said.map(|OverMemory { last, limit_mb, times }| (last.as_millis(), limit_mb, times))
}

impl Server {
    fn counted(&self) -> Option<(u64, u64, u64)> {
        counted(&self.apps)
    }

    /// The server once its agent was started anew.
    fn next_agent(self) -> Self {
        Self { apps: apps(&self.data, &self.runtime, &self.clock), ..self }
    }
}

#[test]
fn each_time_an_app_is_started_again_for_its_memory_is_counted_with_the_limit_it_had() {
    let server = Server::new();
    assert_eq!(server.counted(), None);
    server.goes_over_its_memory();
    server.turn();
    server.turn();
    assert_eq!(server.counted(), Some((1_000, 512, 1)));
    server.routed("preview");
    server.turn();
    server.clock.advance(Duration::from_secs(50));
    server.goes_over_its_memory();
    server.turn();
    assert_eq!(server.counted(), Some((51_000, 256, 2)));
}

#[test]
fn every_replicas_web_process_is_counted_for_its_app() {
    let data = TempDir::new("agent-over-memory-replicas");
    let spec = keep_build(&data, "web", ServiceKind::Web);
    let route = json!({"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1",
        "environment": "production", "replicas": 2});
    std::fs::write(data.path().join("routes.json"), json!({ "routes": [route] }).to_string()).unwrap();
    let (runtime, clock) = (Arc::new(MemoryRuntime::default()), Arc::new(ManualClock::at(1_000)));
    runtime.all_listen_but(&[]);
    let apps = apps(&data, &runtime, &clock);
    apps.launch(("prj_1", "rev_1"), &spec, 2, crate::tests::LIVE, false, None).unwrap();
    let ids: Vec<String> = runtime.processes().unwrap().into_iter().map(|(id, _)| id).collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    for id in &ids {
        runtime.stop_for_memory(id, true);
        runtime.exit(id, None, "");
    }
    assert_eq!(apps.keep_routed(false), Vec::<String>::new());
    assert_eq!(counted(&apps), Some((1_000, 512, 2)));
}

/// Not even handed over, as an agent that is killed does not: what was counted is kept as it is counted, and dropped from
/// the disk once a day has passed.
#[test]
fn an_agent_started_anew_says_what_the_one_before_it_counted_until_it_is_a_day_old() {
    let server = Server::new();
    server.goes_over_its_memory();
    server.turn();
    let next = server.next_agent();
    next.turn();
    assert_eq!(next.counted(), Some((1_000, 512, 1)), "the same, and not once more");
    next.clock.advance(Duration::from_secs(60));
    next.goes_over_its_memory();
    next.turn();
    next.apps.hand_over();
    let last = next.next_agent();
    assert_eq!(last.counted(), Some((61_000, 512, 2)));

    last.clock.advance(weft_domain::OVER_MEMORY_TOLD);
    assert_eq!(last.counted(), None);
    last.turn();
    let kept = std::fs::read(last.data.path().join("apps.json")).unwrap();
    let kept: serde_json::Value = serde_json::from_slice(&kept).unwrap();
    assert_eq!(kept["over_memory"], json!({}));
}
