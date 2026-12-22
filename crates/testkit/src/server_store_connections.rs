//! The `ServerStore` contract's cases on whose a server is, and on servers connected over SSH and the key Weft holds
//! for each.

use weft_domain::{AgentReport, ConnectionKey, ServerConnection, SshTarget, Timestamp};
use weft_ports::ServerStore;

use super::{ours, server, team};

fn key(public_key: &str) -> ConnectionKey {
    ConnectionKey { public_key: public_key.to_owned(), sealed_key: public_key.bytes().rev().collect() }
}

fn connection(id: &str, host: &str) -> ServerConnection {
    ServerConnection {
        id: server(id),
        team: ours(),
        target: SshTarget::parse(host, Some("deploy"), Some("2222")).unwrap(),
        key: Some(key(&format!("ssh-ed25519 AAAA weft@{id}"))),
        host_key: None,
        created_at: Timestamp::from_millis(7),
    }
}

pub async fn keeps_connections_until_asked_for(store: &impl ServerStore) {
    store.connect(connection("srv_b", "b.example")).await.unwrap();
    store.connect(connection("srv_a", "203.0.113.10")).await.unwrap();
    let ids: Vec<String> =
        store.connections(&ours()).await.unwrap().iter().map(|c| c.id.to_string()).collect();
    assert_eq!(ids, ["srv_a", "srv_b"]);
    assert_eq!(
        store.connection(&ours(), &server("srv_b")).await.unwrap(),
        Some(connection("srv_b", "b.example"))
    );
    assert_eq!(store.connection(&ours(), &server("srv_c")).await.unwrap(), None);
    assert!(store.connections(&team("team_b")).await.unwrap().is_empty(), "another team's are not listed");
    let theirs = store.connection(&team("team_b"), &server("srv_b")).await.unwrap();
    assert_eq!(theirs, None, "nor found");
}

/// Forgetting a connection, key and all, when its server is removed: only for its own team, and once.
pub async fn forgets_a_connection_for_its_own_team_alone(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10")).await.unwrap();
    store.connect(connection("srv_b", "b.example")).await.unwrap();
    assert!(
        !store.disconnect(&team("team_b"), &server("srv_a")).await.unwrap(),
        "not another team's to forget"
    );
    assert!(store.connection(&ours(), &server("srv_a")).await.unwrap().is_some());
    assert!(store.disconnect(&ours(), &server("srv_a")).await.unwrap());
    assert!(!store.disconnect(&ours(), &server("srv_a")).await.unwrap(), "once");
    assert_eq!(store.connection(&ours(), &server("srv_a")).await.unwrap(), None);
    let left: Vec<String> =
        store.connections(&ours()).await.unwrap().iter().map(|c| c.id.to_string()).collect();
    assert_eq!(left, ["srv_b"]);
}

pub async fn pins_the_host_key_a_server_first_presented(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10")).await.unwrap();
    store.pin_host_key(&server("srv_a"), "ssh-ed25519 AAAAhost").await.unwrap();
    let pinned = store.connection(&ours(), &server("srv_a")).await.unwrap().unwrap();
    assert_eq!(pinned.host_key.as_deref(), Some("ssh-ed25519 AAAAhost"));
    store.pin_host_key(&server("srv_never"), "ssh-ed25519 AAAAhost").await.unwrap();
    assert_eq!(store.connection(&ours(), &server("srv_never")).await.unwrap(), None);
}

const FIRST: &str = "ssh-ed25519 AAAA weft@srv_a";

async fn held(store: &impl ServerStore) -> Option<ConnectionKey> {
    store.connection(&ours(), &server("srv_a")).await.unwrap().unwrap().key
}

/// Of two rotations, or a rotation and a revocation, the one that read the key first wins (decision 0070).
pub async fn swaps_a_key_only_from_the_one_it_holds(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10")).await.unwrap();
    let (a, s) = (ours(), server("srv_a"));
    assert!(!store.swap_key(&a, &s, Some("ssh-ed25519 CCCC weft@srv_a"), Some(key("x"))).await.unwrap());
    assert!(!store.swap_key(&team("team_b"), &s, Some(FIRST), None).await.unwrap(), "not another team's");
    assert!(!store.swap_key(&a, &s, None, Some(key("x"))).await.unwrap(), "it holds a key");
    assert!(!store.swap_key(&a, &server("srv_never"), None, None).await.unwrap());
    assert_eq!(held(store).await, Some(key(FIRST)));
}

pub async fn rotates_revokes_and_makes_a_key_anew_by_compare_and_set(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10")).await.unwrap();
    let (a, s) = (ours(), server("srv_a"));
    let new = key("ssh-ed25519 BBBB weft@srv_a");
    assert!(store.swap_key(&a, &s, Some(FIRST), Some(new.clone())).await.unwrap());
    assert_eq!(held(store).await, Some(new.clone()));
    assert!(!store.swap_key(&a, &s, Some(FIRST), None).await.unwrap(), "a revocation that read the old key");
    assert!(store.swap_key(&a, &s, Some(&new.public_key), None).await.unwrap());
    assert_eq!(held(store).await, None);
    assert!(!store.swap_key(&a, &s, Some(&new.public_key), Some(key("x"))).await.unwrap());
    let again = key("ssh-ed25519 DDDD weft@srv_a");
    assert!(store.swap_key(&a, &s, None, Some(again.clone())).await.unwrap());
    assert_eq!(held(store).await, Some(again));
}

/// The team whose agent first called for it, whoever calls after and once it is retired too; none for one connected and
/// never heard of.
pub async fn says_whose_each_server_is(store: &impl ServerStore) {
    let (theirs, gone, silent) = (server("srv_theirs"), server("srv_gone"), server("srv_silent"));
    let at = Timestamp::from_millis(5);
    assert!(store.seen(&theirs, &team("team_b"), &AgentReport::new("0.1.0", None), at).await.unwrap());
    assert!(!store.seen(&theirs, &ours(), &AgentReport::new("6.6.6", None), at).await.unwrap());
    assert!(store.bury(&gone, &ours(), at).await.unwrap());
    store.connect(connection("srv_silent", "203.0.113.7")).await.unwrap();
    assert_eq!(store.team_of(&theirs).await.unwrap(), Some(team("team_b")));
    assert_eq!(store.team_of(&gone).await.unwrap(), Some(ours()));
    assert_eq!(store.team_of(&silent).await.unwrap(), None);
}
