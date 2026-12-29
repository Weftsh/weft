//! The `ServerStore` contract's cases on what a server's agent says of it on each call: whether it takes spreads
//! (decision 0178) and memory figures (decision 0257), the release its router runs (decision 0115), and its processor's kind (decision 0094).

use weft_domain::{AgentReport, Arch, Timestamp};
use weft_ports::ServerStore;

use super::{ours, server, team};

async fn says(store: &impl ServerStore, at: u64, takes_spreads: bool) -> bool {
    let report = AgentReport { takes_spreads, ..AgentReport::new("0.1.0", Some(2048)) };
    assert!(store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(at)).await.unwrap());
    store.list(&ours()).await.unwrap().remove(0).takes_spreads
}

/// A server takes spreads as its agent said on its last call: one that says nothing of them takes none, and one that
/// stops saying so takes none again. Another team's agent naming the server changes nothing.
pub async fn keeps_whether_its_agent_takes_spreads_as_it_said_last(store: &impl ServerStore) {
    assert!(!says(store, 1_000, false).await, "an agent that says nothing takes none");
    assert!(says(store, 2_000, true).await, "as its agent said last");
    let theirs = AgentReport::new("6.6.6", None);
    assert!(
        !store.seen(&server("srv_1"), &team("team_b"), &theirs, Timestamp::from_millis(2_500)).await.unwrap()
    );
    assert!(
        store.list(&ours()).await.unwrap().remove(0).takes_spreads,
        "another team's agent changes nothing"
    );
    assert!(!says(store, 3_000, false).await, "an agent that stops saying so takes none again");
}

/// A server takes memory figures as its agent said on its last call: one that goes back to a release that says nothing
/// of them takes none from its next call on.
pub async fn keeps_whether_its_agent_takes_memory_figures_as_it_said_last(store: &impl ServerStore) {
    let mut at = 0;
    for (release, takes_memory) in [("0.4.0", false), ("0.5.0", true), ("0.5.0", true), ("0.4.0", false)] {
        at += 1_000;
        let report = AgentReport { takes_memory, ..AgentReport::new(release, Some(2048)) };
        store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(at)).await.unwrap();
        let kept = store.list(&ours()).await.unwrap().remove(0);
        assert_eq!((kept.agent_version.as_str(), kept.takes_memory), (release, takes_memory));
        assert!(!kept.takes_spreads, "which says nothing of spreads");
    }
}

/// So is whether it runs marketplace services: one that goes back to a release that runs none is given none.
pub async fn keeps_whether_its_agent_runs_services_as_it_said_last(store: &impl ServerStore) {
    for (n, runs_services) in [false, true, true, false].into_iter().enumerate() {
        let report = AgentReport { runs_services, ..AgentReport::new("0.5.0", Some(2048)) };
        store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(n as u64 + 1)).await.unwrap();
        let kept = store.list(&ours()).await.unwrap().remove(0);
        assert_eq!((kept.runs_services, kept.takes_memory), (runs_services, false), "call {n}");
    }
}

/// A server's router runs what its agent said on its last call, beside what the agent runs itself: one that says
/// nothing of it, as an agent of an older release, leaves nothing of what was said before.
pub async fn keeps_what_its_router_runs_as_its_agent_said_last(store: &impl ServerStore) {
    let mut at = 0;
    for (agent, router) in [("0.1.9", Some("0.1.8")), ("0.1.9", Some("0.1.9")), ("0.1.8", None)] {
        at += 1_000;
        let report =
            AgentReport { router_version: router.map(str::to_owned), ..AgentReport::new(agent, None) };
        store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(at)).await.unwrap();
        let kept = store.list(&ours()).await.unwrap().remove(0);
        assert_eq!((kept.agent_version.as_str(), kept.router_version.as_deref()), (agent, router));
    }
}

/// A server's processor is of the kind its agent said on its last call, and of none known once it says none.
pub async fn keeps_its_processors_kind_as_its_agent_said_last(store: &impl ServerStore) {
    let mut at = 0;
    for arch in [None, Some(Arch::X86_64), Some(Arch::Aarch64), None] {
        at += 1_000;
        let report = AgentReport { arch, ..AgentReport::new("0.1.0", Some(2048)) };
        store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(at)).await.unwrap();
        assert_eq!(store.list(&ours()).await.unwrap().remove(0).arch, arch);
    }
}
