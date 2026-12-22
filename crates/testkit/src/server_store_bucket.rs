//! The `ServerStore` contract's case on a team's bucket that does not answer a server (decision 0169).

use weft_domain::{AgentReport, BucketAway, Timestamp};
use weft_ports::ServerStore;

use super::{ours, server, team};

async fn says(store: &impl ServerStore, at: u64, away: Option<&str>) -> Option<BucketAway> {
    let report =
        AgentReport { bucket_away: away.map(str::to_owned), ..AgentReport::new("0.1.0", Some(2048)) };
    assert!(store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(at)).await.unwrap());
    store.list(&ours()).await.unwrap().remove(0).bucket_away
}

/// The first call that says the bucket does not answer sets when; the calls after it keep that time and take their
/// own reason, and the first that does not say so forgets it, so the next time it goes away is timed afresh. Another
/// team's agent naming the server changes none of it.
pub async fn keeps_when_the_bucket_stopped_answering_a_server_until_its_agent_stops_saying_so(
    store: &impl ServerStore,
) {
    let away =
        |since: u64, why: &str| Some(BucketAway { since: Timestamp::from_millis(since), why: why.into() });
    assert_eq!(says(store, 1_000, None).await, None, "a server whose bucket answers");
    assert_eq!(says(store, 2_000, Some("refused to put")).await, away(2_000, "refused to put"));
    assert_eq!(
        says(store, 3_000, Some("timed out")).await,
        away(2_000, "timed out"),
        "the first time is kept"
    );
    let theirs = AgentReport { bucket_away: Some("theirs".into()), ..AgentReport::new("6.6.6", None) };
    assert!(
        !store.seen(&server("srv_1"), &team("team_b"), &theirs, Timestamp::from_millis(3_500)).await.unwrap()
    );
    assert_eq!(store.list(&ours()).await.unwrap().remove(0).bucket_away, away(2_000, "timed out"));
    assert_eq!(says(store, 4_000, None).await, None, "a call that does not say so forgets it");
    assert_eq!(says(store, 5_000, Some("refused to put")).await, away(5_000, "refused to put"));
}

/// An agent says its version and what its bucket answered, whatever that is.
pub async fn takes_text_whatever_a_program_put_in_it(store: &impl ServerStore) {
    let why = Some(crate::HOSTILE.to_owned());
    let report = AgentReport { bucket_away: why, ..AgentReport::new(crate::HOSTILE, Some(2048)) };
    assert!(store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(1)).await.unwrap());
    let kept = store.list(&ours()).await.unwrap().remove(0);
    assert_eq!(kept.agent_version, crate::HOSTILE_KEPT);
    assert_eq!(kept.bucket_away.map(|away| away.why).as_deref(), Some(crate::HOSTILE_KEPT));
}

/// Where a server is and its router's key, each since it began to say it: a call that says neither changes nothing of
/// it, and one that says another starts afresh, so a server never takes the place of one that said it before.
pub async fn keeps_since_when_a_server_says_where_it_is(store: &impl ServerStore) {
    let address = |last: u8| Some(core::net::IpAddr::from([198, 51, 100, last]));
    let steps = [
        (1, None, None, None, None),
        (2, address(1), Some("ed25519:aa"), address(1).map(|a| (a, 2)), Some(("ed25519:aa", 2))),
        (3, address(1), Some("ed25519:aa"), address(1).map(|a| (a, 2)), Some(("ed25519:aa", 2))),
        (4, None, None, address(1).map(|a| (a, 2)), Some(("ed25519:aa", 2))),
        (5, address(1), Some("ed25519:bb"), address(1).map(|a| (a, 2)), Some(("ed25519:bb", 5))),
        (6, address(9), Some("ed25519:bb"), address(9).map(|a| (a, 6)), Some(("ed25519:bb", 5))),
        (7, address(1), Some("ed25519:aa"), address(1).map(|a| (a, 7)), Some(("ed25519:aa", 7))),
    ];
    for (now, address, key, held_address, held_key) in steps {
        let report =
            AgentReport { address, router_key: key.map(str::to_owned), ..AgentReport::new("0.1.0", None) };
        assert!(store.seen(&server("srv_1"), &ours(), &report, Timestamp::from_millis(now)).await.unwrap());
        let record = store.list(&ours()).await.unwrap().remove(0);
        assert_eq!((record.address, record.router_key.as_deref()), (address, key), "as it said last");
        let at = Timestamp::from_millis;
        assert_eq!(record.held.address, held_address.map(|(a, since)| (a, at(since))), "call {now}");
        assert_eq!(
            record.held.router_key,
            held_key.map(|(k, since)| (k.to_owned(), at(since))),
            "call {now}"
        );
    }
}
