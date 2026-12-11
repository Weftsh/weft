//! The `ServerStore` contract's case on whether a server's agent takes spreads (decision 0178).

use weft_domain::{AgentReport, Timestamp};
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
