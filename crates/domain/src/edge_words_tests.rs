//! What the activity log says of a team's edge.

use super::*;

#[test]
fn says_who_took_the_address_and_why() {
    let before = record(Some("srv_1"), Some("srv_2"));
    let offline = |server: &ServerId| (server == &id("srv_1")).then_some(Unfit::Offline);
    let (what, why) = changed(&before, Some(&id("srv_2")), Some(&id("srv_3")), &offline).unwrap();
    assert_eq!(what, "srv_2 took the edge address 203.0.113.50 from srv_1: srv_1 went offline");
    assert_eq!(why, "srv_3 stands by");
    let routerless = |_: &ServerId| Some(Unfit::RouterDown);
    let (what, why) = changed(&before, Some(&id("srv_2")), None, &routerless).unwrap();
    assert_eq!(what, "srv_2 took the edge address 203.0.113.50 from srv_1: srv_1's router stopped answering");
    assert_eq!(why, "nothing stands by");
    let (what, why) = changed(&before, None, None, &routerless).unwrap();
    assert_eq!(what, "no server can take the edge address 203.0.113.50: srv_1's router stopped answering");
    assert_eq!(why, "each name points at its own server until one can");
}

#[test]
fn says_who_stands_by_when_only_the_standby_changed_and_nothing_when_neither_did() {
    let before = record(Some("srv_1"), Some("srv_2"));
    let leaving = |_: &ServerId| Some(Unfit::Leaving);
    let (what, why) = changed(&before, Some(&id("srv_1")), Some(&id("srv_3")), &leaving).unwrap();
    assert_eq!(
        (what.as_str(), why.as_str()),
        ("srv_3 stands by for the edge address 203.0.113.50", "srv_2 is leaving the pool")
    );
    let (what, _) = changed(&before, Some(&id("srv_1")), None, &leaving).unwrap();
    assert_eq!(what, "nothing stands by for the edge address 203.0.113.50");
    let none = |_: &ServerId| None;
    assert_eq!(changed(&before, Some(&id("srv_1")), Some(&id("srv_2")), &none), None);
    let single = record(Some("srv_1"), None);
    assert_eq!(
        choose(Some(&id("srv_1")), None, &[id("srv_2"), id("srv_1")], &[]),
        (Some(id("srv_1")), Some(id("srv_2")))
    );
    assert_eq!(
        changed(&single, Some(&id("srv_1")), Some(&id("srv_2")), &none),
        Some(("srv_2 stands by for the edge address 203.0.113.50".into(), "nothing stood by".into()))
    );
}

#[test]
fn says_when_edge_mode_is_turned_on_and_off() {
    let address: IpAddr = "203.0.113.50".parse().unwrap();
    let (what, why) = turned_on(address, &id("srv_1"), Some(&id("srv_2")));
    assert_eq!(what, "edge mode is on: every app answers at 203.0.113.50, held by srv_1");
    assert_eq!(why, "srv_2 stands by to take it");
    assert_eq!(turned_on(address, &id("srv_1"), None).1, "nothing stands by yet");
    assert_eq!(turned_off(address).0, "edge mode is off: 203.0.113.50 is given back");
}

#[test]
fn says_for_how_many_names_an_address_is_kept_and_until_when_it_is_billed() {
    let edge = EdgeRecord { address: "95.217.0.50".parse().unwrap(), ..record(None, None) };
    let (what, why) = not_given_back(&edge, 2);
    assert_eq!(what, "95.217.0.50 is not given back yet: 2 of Weft's names still lead there");
    assert_eq!(
        why,
        "the DNS provider has not taken Weft's change of them. hetzner bills the address until it is given back, two \
         minutes after the last of them has left it. Weft goes on trying, and what the provider answered is in the \
         control plane's log"
    );
    let (what, why) = not_given_back(&edge, 1);
    assert_eq!(what, "95.217.0.50 is not given back yet: 1 of Weft's names still leads there");
    assert_eq!(
        why,
        "the DNS provider has not taken Weft's change of it. hetzner bills the address until it is given back, two \
         minutes after the name has left it. Weft goes on trying, and what the provider answered is in the control \
         plane's log"
    );
}
