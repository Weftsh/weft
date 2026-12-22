//! The `AlertStore` contract: `weft_testkit::alert_store_contract!((store, guard))`, for a store that keeps the
//! activity log too.

use std::time::Duration;

use weft_domain::ConfirmationWait::{Address, Team};
use weft_domain::{Activity, Alert, AlertEnd, EmailAddress, MOST_ALERT_ADDRESSES, TeamId, Timestamp};
use weft_ports::{ActivityStore, AddedAddress, AlertStore};

const MINUTE: Duration = Duration::from_secs(60);
const LEASE: Duration = Duration::from_secs(600);

fn team(name: &str) -> TeamId {
    TeamId::parse(name).unwrap()
}

fn ours() -> TeamId {
    team("team_a")
}

fn address(text: &str) -> EmailAddress {
    EmailAddress::parse(text).unwrap()
}

fn at(minutes: u64) -> Timestamp {
    Timestamp::from_millis(1_000_000_000 + minutes * 60_000)
}

fn entry(of: &TeamId, minutes: u64, what: &str) -> Activity {
    Activity {
        team: of.clone(),
        at: at(minutes),
        by: "control plane".to_owned(),
        what: what.to_owned(),
        why: format!("because {what}"),
        done: true,
    }
}

/// `ops@example.com` named and confirmed for `of`.
async fn confirmed(store: &impl AlertStore, of: &TeamId, text: &str) {
    let digest = format!("digest of {of} {text}");
    let added = store.add_address(of, &address(text), &digest, at(0), at(60 * 24)).await.unwrap();
    assert_eq!(added, AddedAddress::Waiting);
    assert!(store.confirm(&digest, at(1)).await.unwrap().is_some());
}

pub async fn an_address_waits_for_its_token_and_is_confirmed_once(store: &(impl ActivityStore + AlertStore)) {
    let ops = address("ops@example.com");
    let added = store.add_address(&ours(), &ops, "d1", at(0), at(60)).await.unwrap();
    assert_eq!(added, AddedAddress::Waiting);
    let listed = store.addresses(&ours()).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((&listed[0].address, listed[0].added_at, listed[0].confirmed_at), (&ops, at(0), None));
    assert_eq!(store.waiting("d1", at(5)).await.unwrap(), Some((ours(), ops.clone())));
    assert_eq!(store.waiting("another", at(5)).await.unwrap(), None);
    assert_eq!(store.confirm("d1", at(5)).await.unwrap(), Some((ours(), ops.clone())));
    assert_eq!(store.addresses(&ours()).await.unwrap()[0].confirmed_at, Some(at(5)));
    assert_eq!(store.waiting("d1", at(6)).await.unwrap(), None, "a token works once");
    assert_eq!(store.confirm("d1", at(6)).await.unwrap(), None);
}

pub async fn a_confirmed_address_named_again_is_left_as_it_is(store: &(impl ActivityStore + AlertStore)) {
    let ops = address("ops@example.com");
    store.add_address(&ours(), &ops, "d1", at(0), at(60)).await.unwrap();
    store.confirm("d1", at(5)).await.unwrap();
    let again = store.add_address(&ours(), &ops, "d2", at(7), at(60)).await.unwrap();
    assert_eq!(again, AddedAddress::AlreadyConfirmed);
    assert_eq!(store.waiting("d2", at(8)).await.unwrap(), None, "a confirmed address takes no new token");
    assert_eq!(store.addresses(&ours()).await.unwrap()[0].confirmed_at, Some(at(5)));
}

pub async fn a_token_works_until_its_time_and_naming_it_again_gives_a_new_one(
    store: &(impl ActivityStore + AlertStore),
) {
    let ops = address("ops@example.com");
    store.add_address(&ours(), &ops, "old", at(0), at(60)).await.unwrap();
    assert_eq!(store.waiting("old", at(60)).await.unwrap(), Some((ours(), ops.clone())));
    assert_eq!(store.waiting("old", at(61)).await.unwrap(), None);
    assert_eq!(store.confirm("old", at(61)).await.unwrap(), None, "a token past its time confirms nothing");
    let added = store.add_address(&ours(), &ops, "new", at(70), at(130)).await.unwrap();
    assert_eq!(added, AddedAddress::Waiting);
    assert_eq!(store.addresses(&ours()).await.unwrap().len(), 1, "named again, not twice");
    assert_eq!(store.confirm("old", at(71)).await.unwrap(), None, "the old token works no more");
    assert_eq!(store.confirm("new", at(71)).await.unwrap(), Some((ours(), ops)));
}

pub async fn a_team_names_so_many_addresses_and_no_more(store: &(impl ActivityStore + AlertStore)) {
    for n in 0..MOST_ALERT_ADDRESSES {
        let (named, digest) = (address(&format!("ops{n}@example.com")), format!("d{n}"));
        let added = store.add_address(&ours(), &named, &digest, at(0), at(60)).await.unwrap();
        assert_eq!(added, AddedAddress::Waiting);
    }
    let one_more =
        store.add_address(&ours(), &address("late@example.com"), "late", at(1), at(60)).await.unwrap();
    assert_eq!(one_more, AddedAddress::TooMany);
    assert_eq!(store.waiting("late", at(2)).await.unwrap(), None);
    let named_again =
        store.add_address(&ours(), &address("ops0@example.com"), "d0b", at(10), at(60)).await.unwrap();
    assert_eq!(named_again, AddedAddress::Waiting, "an address it names is named again");
    let theirs =
        store.add_address(&team("team_b"), &address("late@example.com"), "b", at(1), at(60)).await.unwrap();
    assert_eq!(theirs, AddedAddress::Waiting, "another team's addresses are its own");
}

/// Someone has Weft mail a stranger again and again, naming the address over and over or removing it in between.
pub async fn an_address_that_agreed_to_nothing_is_mailed_only_so_often(
    store: &(impl ActivityStore + AlertStore),
) {
    let victim = address("victim@example.com");
    let name = async |digest: &str, minutes| {
        store.add_address(&ours(), &victim, digest, at(minutes), at(minutes + 60)).await.unwrap()
    };
    assert_eq!(name("d0", 0).await, AddedAddress::Waiting);
    assert!(store.remove_address(&ours(), &victim).await.unwrap());
    assert_eq!(name("d2", 9).await, AddedAddress::TooSoon(Address(at(10))), "removing it forgets no mail");
    assert!(store.addresses(&ours()).await.unwrap().is_empty());
    for (digest, minutes) in [("d3", 10), ("d4", 20), ("d5", 30)] {
        assert_eq!(name(digest, minutes).await, AddedAddress::Waiting);
    }
    assert_eq!(name("d6", 40).await, AddedAddress::TooSoon(Address(at(24 * 60))), "four in a day");
    assert_eq!(name("d7", 24 * 60).await, AddedAddress::Waiting);
}

pub async fn an_address_named_again_too_soon_keeps_the_link_it_was_mailed(
    store: &(impl ActivityStore + AlertStore),
) {
    let ops = address("ops@example.com");
    store.add_address(&ours(), &ops, "d0", at(0), at(60)).await.unwrap();
    let again = store.add_address(&ours(), &ops, "d1", at(9), at(69)).await.unwrap();
    assert_eq!(again, AddedAddress::TooSoon(Address(at(10))));
    assert!(store.waiting("d0", at(9)).await.unwrap().is_some(), "the link it was mailed still works");
    assert_eq!(store.waiting("d1", at(9)).await.unwrap(), None);
}

/// Until 22 December 2026 this case held that a seventeenth team's first mail to an address was refused once sixteen had
/// had it mailed that day. A few teams could so keep the address's own from ever confirming it, every day, for the cost
/// of a mail each; now a team's first goes out whoever else asked, and only what follows it shares the address's day.
pub async fn a_team_has_so_many_strangers_mailed_a_day_and_its_first_to_one_waits_for_no_other_teams(
    store: &(impl ActivityStore + AlertStore),
) {
    let next = at(24 * 60);
    for n in 0..20 {
        let named = address(&format!("stranger{n}@example.com"));
        let added = store.add_address(&ours(), &named, &format!("d{n}"), at(0), at(60)).await.unwrap();
        assert_eq!(added, AddedAddress::Waiting);
        store.remove_address(&ours(), &named).await.unwrap();
    }
    let one_more = address("another@example.com");
    let added = store.add_address(&ours(), &one_more, "late", at(1), at(60)).await.unwrap();
    assert_eq!(added, AddedAddress::TooSoon(Team(next)), "a team's day is spent");
    for n in 0..16 {
        let (asking, digest) = (team(&format!("team_{n}")), format!("t{n}"));
        let added = store.add_address(&asking, &one_more, &digest, at(0), at(60)).await.unwrap();
        assert_eq!(added, AddedAddress::Waiting);
    }
    let theirs = team("team_z");
    let added = store.add_address(&theirs, &one_more, "z0", at(1), at(60)).await.unwrap();
    assert_eq!(added, AddedAddress::Waiting, "the first of a team that never had it mailed");
    let added = store.add_address(&theirs, &one_more, "z1", at(11), at(70)).await.unwrap();
    assert_eq!(added, AddedAddress::TooSoon(Address(next)), "an address's day is spent, by seventeen teams");
}

pub async fn a_confirmation_that_was_never_sent_is_not_counted(store: &(impl ActivityStore + AlertStore)) {
    let ops = address("ops@example.com");
    store.add_address(&ours(), &ops, "d0", at(0), at(60)).await.unwrap();
    store.forget_confirmation(&ours(), &ops, at(0)).await.unwrap();
    let again = store.add_address(&ours(), &ops, "d1", at(1), at(60)).await.unwrap();
    assert_eq!(again, AddedAddress::Waiting);
}

pub async fn each_teams_addresses_are_its_own_and_removing_one_stops_it(
    store: &(impl ActivityStore + AlertStore),
) {
    let ops = address("ops@example.com");
    store.add_address(&ours(), &ops, "ours", at(0), at(60)).await.unwrap();
    store.add_address(&team("team_b"), &ops, "theirs", at(1), at(60)).await.unwrap();
    assert_eq!(store.confirm("theirs", at(2)).await.unwrap(), Some((team("team_b"), ops.clone())));
    assert_eq!(store.addresses(&ours()).await.unwrap()[0].confirmed_at, None);
    assert!(store.remove_address(&ours(), &ops).await.unwrap());
    assert!(!store.remove_address(&ours(), &ops).await.unwrap(), "removed already");
    assert!(store.addresses(&ours()).await.unwrap().is_empty());
    assert_eq!(store.confirm("ours", at(3)).await.unwrap(), None, "its token goes with it");
    assert_eq!(store.addresses(&team("team_b")).await.unwrap().len(), 1);
}

pub async fn lists_a_teams_addresses_oldest_first(store: &(impl ActivityStore + AlertStore)) {
    store.add_address(&ours(), &address("b@example.com"), "b", at(0), at(60)).await.unwrap();
    store.add_address(&ours(), &address("a@example.com"), "a", at(1), at(60)).await.unwrap();
    let listed: Vec<String> =
        store.addresses(&ours()).await.unwrap().iter().map(|a| a.address.to_string()).collect();
    assert_eq!(listed, ["b@example.com", "a@example.com"]);
}

pub async fn an_alert_is_kept_with_its_entry_only_for_a_team_with_a_confirmed_address(
    store: &(impl ActivityStore + AlertStore),
) {
    store.add_address(&ours(), &address("ops@example.com"), "waits", at(0), at(60)).await.unwrap();
    store.record_alert(entry(&ours(), 2, "srv_1 went offline")).await.unwrap();
    assert!(store.claim_alerts(at(3), LEASE, 10).await.unwrap().is_empty(), "nobody confirmed yet");
    assert_eq!(store.recent(&ours(), 10).await.unwrap(), [entry(&ours(), 2, "srv_1 went offline")]);
    store.confirm("waits", at(4)).await.unwrap();
    store.record_alert(entry(&ours(), 5, "srv_1 is back online")).await.unwrap();
    let claimed = store.claim_alerts(at(6), LEASE, 10).await.unwrap();
    assert_eq!(claimed.len(), 1);
    assert_eq!((&claimed[0].entry, claimed[0].tries), (&entry(&ours(), 5, "srv_1 is back online"), 1));
    assert!(claimed[0].sent_to.is_empty());
    assert_eq!(store.recent(&ours(), 10).await.unwrap().len(), 2, "both are in the activity log");
}

pub async fn a_claim_is_held_until_its_lease_runs_out(store: &(impl ActivityStore + AlertStore)) {
    confirmed(store, &ours(), "ops@example.com").await;
    store.record_alert(entry(&ours(), 2, "srv_1 went offline")).await.unwrap();
    let first = store.claim_alerts(at(3), LEASE, 10).await.unwrap();
    assert_eq!(first.len(), 1);
    assert!(store.claim_alerts(at(12), LEASE, 10).await.unwrap().is_empty(), "held by the first claim");
    let second = store.claim_alerts(at(13), LEASE, 10).await.unwrap();
    assert_eq!((second.len(), second[0].tries), (1, 2), "taken again once its lease ran out");
    let ops = address("ops@example.com");
    assert!(!store.mailed(&first[0], &ops, at(14)).await.unwrap(), "the first claim is no longer held");
    assert!(!store.end_alert(&first[0], AlertEnd::Sent).await.unwrap());
    assert!(store.end_alert(&second[0], AlertEnd::Sent).await.unwrap());
}

pub async fn an_address_mailed_is_kept_across_claims(store: &(impl ActivityStore + AlertStore)) {
    confirmed(store, &ours(), "ops@example.com").await;
    store.record_alert(entry(&ours(), 2, "srv_1 went offline")).await.unwrap();
    let first = store.claim_alerts(at(3), LEASE, 10).await.unwrap().remove(0);
    let ops = address("ops@example.com");
    assert!(store.mailed(&first, &ops, at(4)).await.unwrap());
    let second = store.claim_alerts(at(14), LEASE, 10).await.unwrap().remove(0);
    assert_eq!(second.sent_to, [ops]);
}

pub async fn counts_a_teams_mails_since_a_time(store: &(impl ActivityStore + AlertStore)) {
    confirmed(store, &ours(), "ops@example.com").await;
    confirmed(store, &ours(), "dev@example.com").await;
    confirmed(store, &team("team_b"), "ops@example.com").await;
    store.record_alert(entry(&ours(), 2, "srv_1 went offline")).await.unwrap();
    store.record_alert(entry(&team("team_b"), 2, "srv_9 went offline")).await.unwrap();
    let claimed = store.claim_alerts(at(3), LEASE, 10).await.unwrap();
    let (ours_alert, theirs): (Vec<Alert>, Vec<Alert>) =
        claimed.into_iter().partition(|a| a.entry.team == ours());
    store.mailed(&ours_alert[0], &address("ops@example.com"), at(4)).await.unwrap();
    store.mailed(&ours_alert[0], &address("dev@example.com"), at(6)).await.unwrap();
    store.mailed(&theirs[0], &address("ops@example.com"), at(6)).await.unwrap();
    assert_eq!(store.mails_since(&ours(), at(4)).await.unwrap(), 2);
    assert_eq!(store.mails_since(&ours(), at(5)).await.unwrap(), 1);
    assert_eq!(store.mails_since(&ours(), at(7)).await.unwrap(), 0);
    assert_eq!(store.mails_since(&team("team_b"), at(0)).await.unwrap(), 1);
}

pub async fn an_ended_alert_is_claimed_no_more(store: &(impl ActivityStore + AlertStore)) {
    confirmed(store, &ours(), "ops@example.com").await;
    for (minutes, end) in [(2, AlertEnd::Sent), (3, AlertEnd::Held), (4, AlertEnd::GaveUp)] {
        store.record_alert(entry(&ours(), minutes, &format!("event {minutes}"))).await.unwrap();
        let claimed = store.claim_alerts(at(minutes), LEASE, 10).await.unwrap();
        assert_eq!(claimed.len(), 1);
        assert!(store.end_alert(&claimed[0], end).await.unwrap());
        assert!(!store.end_alert(&claimed[0], end).await.unwrap(), "ended already");
        assert!(store.claim_alerts(at(minutes + 60), LEASE, 10).await.unwrap().is_empty());
    }
}

pub async fn a_retry_waits_until_its_time(store: &(impl ActivityStore + AlertStore)) {
    confirmed(store, &ours(), "ops@example.com").await;
    store.record_alert(entry(&ours(), 2, "srv_1 went offline")).await.unwrap();
    let first = store.claim_alerts(at(3), LEASE, 10).await.unwrap().remove(0);
    assert!(store.end_alert(&first, AlertEnd::Retry(at(5))).await.unwrap());
    assert!(store.claim_alerts(at(4), LEASE, 10).await.unwrap().is_empty());
    let again = store.claim_alerts(at(5), LEASE, 10).await.unwrap();
    assert_eq!((again.len(), again[0].tries), (1, 2));
    assert_eq!(at(5).plus(MINUTE), at(6));
}

pub async fn hands_out_the_oldest_alerts_first_up_to_its_limit(store: &(impl ActivityStore + AlertStore)) {
    confirmed(store, &ours(), "ops@example.com").await;
    store.record_alert(entry(&ours(), 4, "third")).await.unwrap();
    store.record_alert(entry(&ours(), 2, "first")).await.unwrap();
    store.record_alert(entry(&ours(), 3, "second")).await.unwrap();
    let whats = |claimed: Vec<Alert>| claimed.into_iter().map(|a| a.entry.what).collect::<Vec<_>>();
    assert_eq!(whats(store.claim_alerts(at(5), LEASE, 2).await.unwrap()), ["first", "second"]);
    assert_eq!(whats(store.claim_alerts(at(5), LEASE, 2).await.unwrap()), ["third"]);
}

pub async fn an_alert_is_not_handed_out_before_it_was_raised(store: &(impl ActivityStore + AlertStore)) {
    confirmed(store, &ours(), "ops@example.com").await;
    store.record_alert(entry(&ours(), 10, "srv_1 went offline")).await.unwrap();
    assert!(store.claim_alerts(at(9), LEASE, 10).await.unwrap().is_empty());
    assert_eq!(store.claim_alerts(at(10), LEASE, 10).await.unwrap().len(), 1);
}

pub async fn a_deferred_alert_is_due_at_its_time_and_withdrawn_while_unsent(
    store: &(impl ActivityStore + AlertStore),
) {
    confirmed(store, &ours(), "ops@example.com").await;
    store.enqueue_alert(entry(&ours(), 2, "srv_1 went offline"), at(5)).await.unwrap();
    assert!(store.claim_alerts(at(4), LEASE, 10).await.unwrap().is_empty());
    assert_eq!(store.recent(&ours(), 10).await.unwrap().len(), 0, "enqueue writes the outbox alone");
    assert_eq!(store.withdraw_unsent(&ours(), "srv_1 went offline").await.unwrap(), 1);
    assert!(store.claim_alerts(at(6), LEASE, 10).await.unwrap().is_empty());
}

pub async fn notes_when_a_connection_incident_was_mailed(store: &(impl ActivityStore + AlertStore)) {
    assert_eq!(store.last_incident(&ours(), "server:srv_1").await.unwrap(), None);
    store.note_incident(&ours(), "server:srv_1", at(3)).await.unwrap();
    assert_eq!(store.last_incident(&ours(), "server:srv_1").await.unwrap(), Some(at(3)));
    store.note_incident(&ours(), "server:srv_1", at(8)).await.unwrap();
    assert_eq!(store.last_incident(&ours(), "server:srv_1").await.unwrap(), Some(at(8)));
    assert_eq!(store.last_incident(&team("team_b"), "server:srv_1").await.unwrap(), None);
}

#[macro_export]
macro_rules! alert_store_contract {
    (async $make:expr, $run:path) => {
        mod alert_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__alert_store_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod alert_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__alert_store_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __alert_store_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(alert_store; $($how)+;
            an_address_waits_for_its_token_and_is_confirmed_once,
            a_confirmed_address_named_again_is_left_as_it_is,
            a_token_works_until_its_time_and_naming_it_again_gives_a_new_one,
            a_team_names_so_many_addresses_and_no_more,
            an_address_that_agreed_to_nothing_is_mailed_only_so_often,
            an_address_named_again_too_soon_keeps_the_link_it_was_mailed,
            a_team_has_so_many_strangers_mailed_a_day_and_its_first_to_one_waits_for_no_other_teams,
            a_confirmation_that_was_never_sent_is_not_counted,
            each_teams_addresses_are_its_own_and_removing_one_stops_it,
            lists_a_teams_addresses_oldest_first,
            an_alert_is_kept_with_its_entry_only_for_a_team_with_a_confirmed_address,
            a_claim_is_held_until_its_lease_runs_out,
            an_address_mailed_is_kept_across_claims,
            counts_a_teams_mails_since_a_time,
            an_ended_alert_is_claimed_no_more,
            a_retry_waits_until_its_time,
            hands_out_the_oldest_alerts_first_up_to_its_limit,
            an_alert_is_not_handed_out_before_it_was_raised,
            a_deferred_alert_is_due_at_its_time_and_withdrawn_while_unsent,
            notes_when_a_connection_incident_was_mailed);
    };
}
