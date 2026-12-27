//! The `ServerStore` contract's cases on whose a server is, and on servers connected over SSH and the key Weft holds
//! for each.

use weft_domain::{
    AgentReport, ConnectionKey, NeedsPlan, ServerCap, ServerConnection, ServerLabel, SshTarget, Standing,
    Timestamp,
};
use weft_ports::{KeySeen, ServerStore};

use super::{ours, server, team};

/// A server is the team's whose agent first called for it: another team's agent naming it changes nothing and
/// is told so, never sees it, and cannot label it.
pub async fn keeps_each_server_its_teams_and_refuses_another_teams_agent(store: &impl ServerStore) {
    let at = Timestamp::from_millis;
    assert!(
        store.seen(&server("srv_1"), &ours(), &AgentReport::new("0.1.0", Some(2048)), at(5)).await.unwrap()
    );
    assert!(
        !store
            .seen(&server("srv_1"), &team("team_b"), &AgentReport::new("6.6.6", None), at(9))
            .await
            .unwrap()
    );
    let record = store.list(&ours()).await.unwrap().remove(0);
    assert_eq!((record.agent_version.as_str(), record.last_seen.as_millis()), ("0.1.0", 5), "unchanged");
    assert!(store.list(&team("team_b")).await.unwrap().is_empty());
    let previews = ServerLabel::parse_set("preview").unwrap();
    assert!(!store.label(&team("team_b"), &server("srv_1"), previews).await.unwrap());
    assert!(
        store.seen(&server("srv_2"), &team("team_b"), &AgentReport::new("0.1.0", None), at(6)).await.unwrap()
    );
    let theirs: Vec<String> =
        store.list(&team("team_b")).await.unwrap().iter().map(|r| r.id.to_string()).collect();
    assert_eq!(theirs, ["srv_2"]);
}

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
        keep_key: true,
        key_mark: 0,
        created_at: Timestamp::from_millis(7),
    }
}

pub async fn keeps_connections_until_asked_for(store: &impl ServerStore) {
    store.connect(connection("srv_b", "b.example"), None).await.unwrap().unwrap();
    store.connect(connection("srv_a", "203.0.113.10"), None).await.unwrap().unwrap();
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

/// By team, then by id, a team named twice once, whether or not its server has called in.
pub async fn says_which_servers_of_the_teams_asked_for_are_connected(store: &impl ServerStore) {
    for (id, of) in [("srv_e", "team_a"), ("srv_c", "team_b"), ("srv_b", "team_a"), ("srv_a", "team_c")] {
        let connected = ServerConnection { team: team(of), ..connection(id, "203.0.113.10") };
        store.connect(connected, None).await.unwrap().unwrap();
    }
    let (report, at) = (AgentReport::new("0.1.0", None), Timestamp::from_millis(5));
    for id in ["srv_b", "srv_d"] {
        assert!(store.seen(&server(id), &ours(), &report, at).await.unwrap());
    }
    let asked = ["team_c", "team_a", "team_none", "team_c"].map(team);
    let expected = [("team_a", "srv_b"), ("team_a", "srv_e"), ("team_c", "srv_a")];
    let expected = expected.map(|(of, id)| (team(of), server(id)));
    assert_eq!(store.connection_ids_of(&asked).await.unwrap(), expected, "and none of team_b's");
    assert_eq!(store.connection_ids_of(&[]).await.unwrap(), [], "no team asked for is no server");
}

/// Forgetting a connection, key and all, when its server is removed: only for its own team, and once.
pub async fn forgets_a_connection_for_its_own_team_alone(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10"), None).await.unwrap().unwrap();
    store.connect(connection("srv_b", "b.example"), None).await.unwrap().unwrap();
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

/// A team held to a number of servers without a plan (decision 0087) keeps that many: one counts once whether it was
/// connected, has called in or both, a retired one and another team's not at all, and a team on a plan is held to none.
pub async fn connects_no_server_past_what_its_team_may_hold(store: &impl ServerStore) {
    let cap = Some(ServerCap { most: 2, why: NeedsPlan::ThirdServer });
    let (report, at) = (AgentReport::new("0.1.0", Some(2048)), Timestamp::from_millis);
    store.seen(&server("srv_theirs"), &team("team_b"), &report, at(5)).await.unwrap();
    assert_eq!(store.connect(connection("srv_a", "203.0.113.10"), cap).await.unwrap(), Ok(()));
    store.seen(&server("srv_a"), &ours(), &report, at(6)).await.unwrap();
    store.seen(&server("srv_b"), &ours(), &report, at(6)).await.unwrap();
    let third = || connection("srv_c", "203.0.113.12");
    assert_eq!(store.connect(third(), cap).await.unwrap(), Err(NeedsPlan::ThirdServer));
    assert_eq!(store.connection(&ours(), &server("srv_c")).await.unwrap(), None, "a refused one is not kept");
    assert!(store.stand(&server("srv_a"), Standing::Active, Standing::Draining, true).await.unwrap());
    assert_eq!(
        store.connect(third(), cap).await.unwrap(),
        Err(NeedsPlan::ThirdServer),
        "draining, it is held"
    );
    assert!(store.retire(&server("srv_a")).await.unwrap());
    assert_eq!(store.connect(third(), cap).await.unwrap(), Ok(()), "a place was freed");
    assert_eq!(store.connect(connection("srv_d", "203.0.113.13"), None).await.unwrap(), Ok(()));
}

pub async fn pins_the_host_key_a_server_first_presented(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10"), None).await.unwrap().unwrap();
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
    store.connect(connection("srv_a", "203.0.113.10"), None).await.unwrap().unwrap();
    let (a, s) = (ours(), server("srv_a"));
    assert!(
        !store.swap_key(&a, &s, KeySeen::Key("ssh-ed25519 CCCC weft@srv_a"), Some(key("x"))).await.unwrap()
    );
    assert!(
        !store.swap_key(&team("team_b"), &s, KeySeen::Key(FIRST), None).await.unwrap(),
        "not another team's"
    );
    assert!(
        !store.swap_key(&a, &s, KeySeen::NoKey { stamp: 9 }, Some(key("x"))).await.unwrap(),
        "it holds a key"
    );
    assert!(!store.swap_key(&a, &server("srv_never"), KeySeen::NoKey { stamp: 9 }, None).await.unwrap());
    assert_eq!(held(store).await, Some(key(FIRST)));
}

pub async fn rotates_revokes_and_makes_a_key_anew_by_compare_and_set(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10"), None).await.unwrap().unwrap();
    let (a, s) = (ours(), server("srv_a"));
    let new = key("ssh-ed25519 BBBB weft@srv_a");
    assert!(store.swap_key(&a, &s, KeySeen::Key(FIRST), Some(new.clone())).await.unwrap());
    assert_eq!(held(store).await, Some(new.clone()));
    assert!(
        !store.swap_key(&a, &s, KeySeen::Key(FIRST), None).await.unwrap(),
        "a revocation that read the old key"
    );
    assert!(store.swap_key(&a, &s, KeySeen::Key(&new.public_key), None).await.unwrap());
    assert_eq!(held(store).await, None);
    assert!(!store.swap_key(&a, &s, KeySeen::Key(&new.public_key), Some(key("x"))).await.unwrap());
    let again = key("ssh-ed25519 DDDD weft@srv_a");
    assert!(store.swap_key(&a, &s, KeySeen::NoKey { stamp: 9 }, Some(again.clone())).await.unwrap());
    assert_eq!(held(store).await, Some(again));
}

/// Whether the key is kept, and the install stamp it counts from (decision 0251).
async fn counts(store: &impl ServerStore) -> (bool, u64) {
    let connection = store.connection(&ours(), &server("srv_a")).await.unwrap().unwrap();
    (connection.keep_key, connection.key_mark)
}

/// A key stored where none was held counts as not kept, and from the stamp its caller took; one in place of another leaves
/// both as they were.
pub async fn a_key_stored_where_none_was_held_counts_afresh(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10"), None).await.unwrap().unwrap();
    let (a, s, next) = (ours(), server("srv_a"), "ssh-ed25519 BBBB weft@srv_a");
    assert!(store.swap_key(&a, &s, KeySeen::Key(FIRST), Some(key(next))).await.unwrap());
    assert_eq!(counts(store).await, (true, 0), "one key in place of another");
    assert!(store.swap_key(&a, &s, KeySeen::Key(next), None).await.unwrap());
    assert!(store.swap_key(&a, &s, KeySeen::NoKey { stamp: 9 }, Some(key(FIRST))).await.unwrap());
    assert_eq!(counts(store).await, (false, 9), "stored where none was held");
    assert!(store.swap_key(&a, &s, KeySeen::Key(FIRST), Some(key(next))).await.unwrap());
    assert_eq!(counts(store).await, (false, 9), "one key in place of another again");
}

/// The team whose agent first called for it, whoever calls after and once it is retired too; none for one connected and
/// never heard of.
pub async fn says_whose_each_server_is(store: &impl ServerStore) {
    let (theirs, gone, silent) = (server("srv_theirs"), server("srv_gone"), server("srv_silent"));
    let at = Timestamp::from_millis(5);
    assert!(store.seen(&theirs, &team("team_b"), &AgentReport::new("0.1.0", None), at).await.unwrap());
    assert!(!store.seen(&theirs, &ours(), &AgentReport::new("6.6.6", None), at).await.unwrap());
    assert!(store.bury(&gone, &ours(), at).await.unwrap());
    store.connect(connection("srv_silent", "203.0.113.7"), None).await.unwrap().unwrap();
    assert_eq!(store.team_of(&theirs).await.unwrap(), Some(team("team_b")));
    assert_eq!(store.team_of(&gone).await.unwrap(), Some(ours()));
    assert_eq!(store.team_of(&silent).await.unwrap(), None);
}
