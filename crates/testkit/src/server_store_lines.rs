//! The `ServerStore` contract's cases on whether Weft's own lines may be taken from a server: the consent to send
//! something off a customer's server, so off is what every server is until its own team says otherwise.

use weft_domain::{AgentReport, ServerId, Standing, TeamId, Timestamp};
use weft_ports::ServerStore;

use super::{ours, seen, server, team};

/// Switches one of `of`'s servers, and says what the store said.
async fn switch(store: &impl ServerStore, of: &TeamId, id: &str, to: bool) -> bool {
    store.send_lines(of, &server(id), to).await.unwrap()
}

/// Holds which of `of`'s servers are on to `ids`, and no others.
async fn holds(store: &impl ServerStore, of: &TeamId, ids: &[&str], why: &str) {
    let on: Vec<String> = store.sending_lines(of).await.unwrap().iter().map(ServerId::to_string).collect();
    assert_eq!(on, ids, "{why}");
}

/// Every new server is off. One switched on or off leaves the others as they were, switching it twice is as once, and
/// its agent's calls change it neither way.
pub async fn takes_lines_from_no_server_until_its_team_switches_it_on(store: &impl ServerStore) {
    for id in ["srv_a", "srv_b", "srv_a"] {
        seen(store, id).await;
    }
    holds(store, &ours(), &[], "a new server is off, and its agent's calls leave it so").await;
    let turns: [(&str, bool, &[&str]); 5] = [
        ("srv_a", true, &["srv_a"]),
        ("srv_a", true, &["srv_a"]),
        ("srv_b", true, &["srv_a", "srv_b"]),
        ("srv_a", false, &["srv_b"]),
        ("srv_a", false, &["srv_b"]),
    ];
    for (id, to, left) in turns {
        assert!(switch(store, &ours(), id, to).await, "{id} is its team's");
        holds(store, &ours(), left, "the one switched, and no other").await;
        seen(store, "srv_a").await;
        seen(store, "srv_b").await;
        holds(store, &ours(), left, "an agent's call changes neither").await;
    }
}

/// Another team neither switches a server nor is told of it, and one with no record cannot be switched on ahead of its
/// agent's first call.
pub async fn switches_lines_for_a_servers_own_team_alone(store: &impl ServerStore) {
    let other = team("team_b");
    seen(store, "srv_a").await;
    let report = AgentReport::new("0.1.0", Some(1024));
    store.seen(&server("srv_theirs"), &other, &report, Timestamp::from_millis(1)).await.unwrap();
    assert!(!switch(store, &other, "srv_a", true).await, "another team's server");
    holds(store, &ours(), &[], "not switched on by another team").await;
    holds(store, &other, &[], "nor told to it").await;
    assert!(switch(store, &ours(), "srv_a", true).await);
    assert!(switch(store, &other, "srv_theirs", true).await);
    assert!(!switch(store, &other, "srv_a", false).await, "another team's server");
    assert!(!switch(store, &ours(), "srv_new", true).await, "no such server");
    seen(store, "srv_new").await;
    holds(store, &ours(), &["srv_a"], "not switched off by another team, and a new one is off").await;
    holds(store, &other, &["srv_theirs"], "its own alone").await;
}

/// A server that was on is off from the moment it is retired, and is not switched on again. While it drains it is still
/// its team's to switch.
pub async fn takes_no_lines_from_a_retired_server(store: &impl ServerStore) {
    let a = server("srv_a");
    for id in ["srv_a", "srv_b"] {
        seen(store, id).await;
        assert!(switch(store, &ours(), id, true).await);
    }
    assert!(store.stand(&a, Standing::Active, Standing::Draining, true).await.unwrap());
    holds(store, &ours(), &["srv_a", "srv_b"], "draining is not retired").await;
    assert!(store.retire(&a).await.unwrap());
    holds(store, &ours(), &["srv_b"], "off as soon as it is retired").await;
    assert!(!switch(store, &ours(), "srv_a", true).await, "it is retired");
    seen(store, "srv_a").await;
    holds(store, &ours(), &["srv_b"], "a late call does not bring it back").await;
}

/// And one given up on before its agent ever called in, also when that agent calls in afterwards.
pub async fn takes_no_lines_from_a_buried_server(store: &impl ServerStore) {
    assert!(store.bury(&server("srv_quiet"), &ours(), Timestamp::from_millis(5_000)).await.unwrap());
    assert!(!switch(store, &ours(), "srv_quiet", true).await, "it is retired");
    seen(store, "srv_quiet").await;
    assert!(!switch(store, &ours(), "srv_quiet", true).await, "its agent's call does not change that");
    holds(store, &ours(), &[], "retired, whatever its agent says").await;
}
