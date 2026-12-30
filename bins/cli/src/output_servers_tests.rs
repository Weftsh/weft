//! What the CLI says of a server that is drained, takes apps again, or leaves.

use super::*;

/// `web/dashboard/src/server-words.test.ts` holds the dashboard to the same words.
const ONE_STAYS: &str = "shop-db stays on srv_1 and goes on running: a service does not move. To have it on another \
                         server, back it up, delete it once the backup is complete, then provision it there, restore the \
                         backup and link it to its apps again.";

fn several_stay(names: &str) -> String {
    format!(
        "{names} stay on srv_1 and go on running: a service does not move. To have one on another server, back it up, \
         delete it once its backup is complete, then provision it there, restore the backup and link it to \
         its apps again."
    )
}

#[test]
fn says_what_a_drain_began_and_each_record_to_change_by_hand_last() {
    use weft_contracts::{DomainRecord, DomainView, MoveView, ServerDrained};
    let moving = MoveView {
        id: "mov_1".to_owned(),
        app: "shop".to_owned(),
        from: "srv_1".to_owned(),
        to: "srv_2".to_owned(),
        phase: "booked".to_owned(),
    };
    let record = DomainRecord {
        kind: "A".to_owned(),
        name: "@".to_owned(),
        zone: "example.com".to_owned(),
        value: "203.0.113.2".to_owned(),
    };
    let domain = |records| DomainView {
        domain: "example.com".to_owned(),
        url: "https://example.com".to_owned(),
        records,
        status: None,
        status_detail: None,
    };
    let drained = ServerDrained {
        id: "srv_1".to_owned(),
        apps: 1,
        moving: Some(moving),
        repoint: vec![domain(vec![record])],
        services: Vec::new(),
    };
    assert_eq!(
        text(&Done::ServerDrained(drained.clone())),
        "Moving shop from srv_1 to srv_2.\npoint example.com's A record at srv_2's address, 203.0.113.2"
    );
    let with_service = ServerDrained { services: vec!["shop-db".to_owned()], ..drained.clone() };
    assert_eq!(
        text(&Done::ServerDrained(with_service)),
        format!(
            "Moving shop from srv_1 to srv_2.\n{ONE_STAYS}\npoint example.com's A record at srv_2's address, \
             203.0.113.2"
        )
    );
    let no_address = ServerDrained { repoint: vec![domain(Vec::new())], ..drained.clone() };
    assert!(text(&Done::ServerDrained(no_address)).ends_with("which its agent has not said yet"));
    let more = ServerDrained { apps: 3, repoint: Vec::new(), ..drained.clone() };
    assert_eq!(
        text(&Done::ServerDrained(more)),
        "Moving shop from srv_1 to srv_2: srv_1 is draining, and its other 2 apps move after it, one at a time."
    );
    let two = ServerDrained { apps: 2, repoint: Vec::new(), ..drained.clone() };
    assert_eq!(
        text(&Done::ServerDrained(two)),
        "Moving shop from srv_1 to srv_2: srv_1 is draining, and its other app moves after it."
    );
    let empty = ServerDrained { apps: 0, moving: None, repoint: Vec::new(), ..drained };
    assert_eq!(text(&Done::ServerDrained(empty.clone())), "srv_1 is draining, and runs no apps.");
    for (services, stay) in [
        (&["shop-db"][..], ONE_STAYS.to_owned()),
        (&["cache", "shop-db"], several_stay("cache and shop-db")),
        (&["cache", "search", "shop-db"], several_stay("cache, search and shop-db")),
    ] {
        let services = services.iter().map(|&name| name.to_owned()).collect();
        assert_eq!(
            text(&Done::ServerDrained(ServerDrained { services, ..empty.clone() })),
            format!("srv_1 is draining, and runs no apps.\n{stay}")
        );
    }
}

#[test]
fn says_a_server_takes_apps_again_and_which_move_goes_on() {
    use weft_contracts::{MoveView, ServerUndrained};
    let moving = MoveView {
        id: "mov_1".to_owned(),
        app: "shop's production".to_owned(),
        from: "srv_1".to_owned(),
        to: "srv_2".to_owned(),
        phase: "staged".to_owned(),
    };
    let undrained = ServerUndrained { id: "srv_1".to_owned(), was_draining: true, moving: Some(moving) };
    assert_eq!(
        text(&Done::ServerUndrained(undrained.clone())),
        "srv_1 takes apps again. shop's production still moves to srv_2, as it had begun to; nothing more moves off \
         srv_1."
    );
    let idle = ServerUndrained { moving: None, ..undrained.clone() };
    assert_eq!(
        text(&Done::ServerUndrained(idle)),
        "srv_1 takes apps again. The apps already moved off it stay moved."
    );
    let active = ServerUndrained { was_draining: false, moving: None, ..undrained };
    assert_eq!(text(&Done::ServerUndrained(active)), "srv_1 was not draining: it takes apps.");
}

#[test]
fn says_which_domain_still_pointed_at_a_server_removed_or_destroyed_last() {
    use weft_contracts::{CloudServerDestroyed, DomainRecord, DomainView, ServerRemoved};
    let record = DomainRecord {
        kind: "A".to_owned(),
        name: "@".to_owned(),
        zone: "example.com".to_owned(),
        value: "203.0.113.2".to_owned(),
    };
    let domain = DomainView {
        domain: "example.com".to_owned(),
        url: "https://example.com".to_owned(),
        records: vec![record],
        status: None,
        status_detail: None,
    };
    let removed = ServerRemoved {
        id: "srv_1".to_owned(),
        taken_off: true,
        left: None,
        repoint: vec![domain.clone()],
        bucket_key: None,
    };
    assert_eq!(
        text(&Done::ServerRemoved(removed)),
        "Removed srv_1 and took Weft off it.\nexample.com still pointed at srv_1: point its A record at 203.0.113.2"
    );
    let gone = CloudServerDestroyed {
        id: "srv_2".to_owned(),
        provider: "hetzner".to_owned(),
        repoint: Vec::new(),
        bucket_key: None,
    };
    assert_eq!(text(&Done::CloudServerDestroyed(gone.clone())), "Destroyed srv_2 in hetzner.");
    let unsaid = DomainView { records: Vec::new(), ..domain };
    let pointed = CloudServerDestroyed { repoint: vec![unsaid], ..gone };
    assert!(text(&Done::CloudServerDestroyed(pointed)).ends_with("whose agent has not said its address yet"));
}

/// Where anyone may sign up someone added is asked, and says yes at an address only this answer gives.
/// The line of a key to take off by hand stays last: it is copied whole.
#[test]
fn says_what_to_do_about_the_buckets_key_a_server_that_left_was_handed() {
    use weft_contracts::{BucketKeyHeld, CloudServerDestroyed, ServerRemoved};
    let held = Some(BucketKeyHeld {
        bucket: "acme-weft".to_owned(),
        access_key_id: "AKIAACME".to_owned(),
        advice: "srv_1 could read the key AKIAACME: make a new one".to_owned(),
    });
    let said = "srv_1 could read the key AKIAACME: make a new one.";
    let removed = ServerRemoved {
        id: "srv_1".to_owned(),
        taken_off: true,
        left: Some("remove this line:\n  ssh-ed25519 AAAA".to_owned()),
        repoint: Vec::new(),
        bucket_key: held.clone(),
    };
    assert_eq!(
        text(&Done::ServerRemoved(removed)),
        format!("Removed srv_1 and took Weft off it.\n{said}\nremove this line:\n  ssh-ed25519 AAAA")
    );
    let gone = CloudServerDestroyed {
        id: "srv_1".to_owned(),
        provider: "hetzner".to_owned(),
        repoint: Vec::new(),
        bucket_key: held,
    };
    assert_eq!(text(&Done::CloudServerDestroyed(gone)), format!("Destroyed srv_1 in hetzner.\n{said}"));
}
