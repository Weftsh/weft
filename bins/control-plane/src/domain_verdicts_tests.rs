//! What `specs/tla/DomainLooks.tla` claims, held to the code: the names of its claims are in each test.

use super::*;

const AT: Timestamp = Timestamp::from_millis(1_000_000);

fn www() -> CustomDomain {
    CustomDomain::parse("www.shop.com", &[]).unwrap()
}

fn against(address: &str) -> Against {
    ("shop.weft.sh".to_owned(), BTreeSet::from([address.parse().unwrap()]))
}

/// `NeverBack` (`must-fail-unordered`): a slow look that began before DNS changed ends after a newer one.
#[test]
fn a_look_begun_earlier_never_takes_the_place_of_a_later_one() {
    let (verdicts, here) = (Verdicts::default(), against("95.217.0.10"));
    let slow = verdicts.ask(&www(), &here, AT).look.unwrap();
    let newer = verdicts.begin(&www(), &here, AT);
    newer.keep(DomainStatus::Waiting);
    slow.keep(DomainStatus::Live);
    assert_eq!(verdicts.last(&www(), &here), Some(DomainStatus::Waiting));
}

/// `GoneStaysGone` (`must-fail-remembers`): the domain is removed, and added again, while a look is under way.
#[test]
fn a_look_begun_before_the_domain_was_removed_is_not_kept() {
    let (verdicts, here) = (Verdicts::default(), against("95.217.0.10"));
    let before = verdicts.ask(&www(), &here, AT).look.unwrap();
    verdicts.forget("www.shop.com");
    let again = verdicts.ask(&www(), &here, AT);
    before.keep(DomainStatus::Live);
    assert_eq!(verdicts.last(&www(), &here), None);
    assert!(verdicts.ask(&www(), &here, AT).look.is_none(), "the newer look still counts as under way");
    again.look.unwrap().keep(DomainStatus::Waiting);
    assert_eq!(verdicts.last(&www(), &here), Some(DomainStatus::Waiting));
}

/// `KeepsLooking` (`must-fail-leaks`): a look that panicked or was given up.
#[tokio::test]
async fn a_look_that_dies_wakes_who_waits_and_leaves_room_for_the_next() {
    let (verdicts, here) = (Verdicts::default(), against("95.217.0.10"));
    let mut asked = verdicts.ask(&www(), &here, AT);
    drop(asked.look.take());
    assert!(asked.wait.unwrap().changed().await.is_err(), "it is over");
    assert!(verdicts.ask(&www(), &here, AT).look.is_some());
}

/// `OwnAddress` (`must-fail-anyaddress`) and `OneLook`: an old verdict is the answer and one look is started for it,
/// and where production moved to it is none.
#[test]
fn an_old_verdict_answers_for_its_own_address_alone_and_starts_one_look() {
    let (verdicts, here, moved) = (Verdicts::default(), against("95.217.0.10"), against("95.217.0.11"));
    verdicts.begin(&www(), &here, AT).keep(DomainStatus::Live);
    let recent = verdicts.ask(&www(), &here, AT.plus(Duration::from_secs(19)));
    assert!(recent.look.is_none() && recent.wait.is_none());
    let later = AT.plus(Duration::from_secs(23 * 3_600));
    let (first, second) = (verdicts.ask(&www(), &here, later), verdicts.ask(&www(), &here, later));
    assert!(first.look.is_some() && second.look.is_none());
    assert!(first.wait.is_none() && second.wait.is_none(), "neither waits: there is a verdict");
    assert_eq!(verdicts.last(&www(), &here), Some(DomainStatus::Live));
    assert_eq!(verdicts.last(&www(), &moved), None);
    let elsewhere = verdicts.ask(&www(), &moved, later);
    assert!(elsewhere.look.is_some() && elsewhere.wait.is_some());
}

#[test]
fn lets_go_of_a_verdict_nobody_asked_for_in_a_day() {
    let (verdicts, here) = (Verdicts::default(), against("95.217.0.10"));
    verdicts.begin(&www(), &here, AT).keep(DomainStatus::Live);
    let asked = AT.plus(Duration::from_secs(3_600));
    drop(verdicts.ask(&www(), &here, asked));
    verdicts.let_go(AT.plus(LET_GO_AFTER));
    assert_eq!(verdicts.count(), 1, "asked for an hour after it was made");
    verdicts.let_go(asked.plus(LET_GO_AFTER));
    assert_eq!(verdicts.count(), 0);
}
