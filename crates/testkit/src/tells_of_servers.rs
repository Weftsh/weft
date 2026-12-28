//! The `TellsOfServers` contract (decisions 0074, 0177 and 0196, `specs/tla/ServerOffline.tla`):
//! `weft_testkit::tells_of_servers_contract!(((servers, activity), guard))`, or `(async make(), run)`, the servers and
//! the activity log of one store.

use std::time::Duration;

use weft_domain::{Activity, AgentReport, EmailAddress, ServerRecord, Standing, Timestamp};
use weft_ports::{ActivityStore, AlertStore, EndOf, Mail, ServerStore, TellsOfServers, Word};

use super::server_store::{ours, server};

#[path = "tells_of_servers_buried.rs"]
mod buried;
pub use buried::*;
#[path = "tells_of_servers_stand.rs"]
mod stand;
pub use stand::*;

fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

/// An entry of the team of `server("srv_1")`, at `ms`.
pub fn entry(ms: u64, what: &str) -> Activity {
    let (what, why) = (what.to_owned(), format!("because {what}"));
    Activity { team: ours(), at: at(ms), by: "weft".to_owned(), what, why, done: true }
}

/// `what` in the activity log and nothing mailed.
pub fn word(ms: u64, what: &str) -> Word {
    Word { entry: entry(ms, what), mail: Mail::None }
}

/// A word no store can write whole, whose entry could be: its alert holds a NUL, which no text column of Postgres's
/// takes. The team needs a confirmed address for it to be written at all.
pub(super) fn unwritable(ms: u64, what: &str) -> Word {
    Word { mail: Mail::From { alert: entry(ms, "nobody can read \0 this"), due: at(ms) }, ..word(ms, what) }
}

async fn called(store: &impl ServerStore, id: &str, ms: u64) {
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(store.seen(&server(id), &ours(), &report, at(ms)).await.unwrap());
}

async fn told_since(store: &impl ServerStore, id: &str) -> Option<Timestamp> {
    let all: Vec<ServerRecord> = store.list(&ours()).await.unwrap();
    all.into_iter().find(|r| r.id == server(id)).unwrap().offline_since
}

/// What the team's activity log says, oldest first.
pub async fn said(log: &impl ActivityStore) -> Vec<String> {
    let mut entries = log.recent(&ours(), 100).await.unwrap();
    entries.reverse();
    entries.into_iter().map(|entry| entry.what).collect()
}

/// What is mailed by `ms`, each alert claimed for a minute.
pub async fn mailed_by(log: &impl AlertStore, ms: u64) -> Vec<String> {
    let due = log.claim_alerts(at(ms), Duration::from_secs(60), 100).await.unwrap();
    due.into_iter().map(|alert| alert.entry.what).collect()
}

/// `ops@example.com` confirmed for the team.
pub async fn confirmed(log: &impl AlertStore) {
    let ops = EmailAddress::parse("ops@example.com").unwrap();
    log.add_address(&ours(), &ops, "digest", at(0), at(1_000)).await.unwrap();
    assert!(log.confirm("digest", at(1)).await.unwrap().is_some());
}

/// Going offline is told once, judged against the last call the store holds, with its entry in the log; and an agent's
/// call never changes what the team was told.
pub async fn tells_a_team_once_its_server_goes_offline<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let srv = server("srv_1");
    called(store, "srv_1", 10_000).await;
    assert_eq!(told_since(store, "srv_1").await, None, "a new server is online");
    let word = word(70_000, "offline");
    assert!(store.went_offline(log, &srv, at(10_000), &word).await.unwrap());
    assert!(!store.went_offline(log, &srv, at(10_000), &word).await.unwrap(), "told once");
    assert_eq!(said(log).await, ["offline"]);
    called(store, "srv_1", 90_000).await;
    assert_eq!(told_since(store, "srv_1").await, Some(at(10_000)), "a call leaves what was told");
}

pub async fn tells_nothing_of_what_did_not_change<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let (srv, none, word) = (server("srv_1"), server("srv_none"), word(70_000, "offline"));
    called(store, "srv_1", 10_000).await;
    assert!(!store.went_offline(log, &srv, at(9_999), &word).await.unwrap(), "it called since");
    assert!(!store.came_back(log, &srv, at(10_000), at(0), &word).await.unwrap(), "never told offline");
    assert!(!store.went_offline(log, &none, at(10_000), &word).await.unwrap(), "no such server");
    assert!(said(log).await.is_empty());
}

/// Coming back is told once, only once its agent has called after the cutoff, and a server back online can be told
/// offline again.
pub async fn tells_a_team_once_its_server_is_back<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let srv = server("srv_1");
    called(store, "srv_1", 10_000).await;
    assert!(store.went_offline(log, &srv, at(10_000), &word(70_000, "offline")).await.unwrap());
    called(store, "srv_1", 90_000).await;
    let back = word(91_000, "back");
    assert!(
        !store.came_back(log, &srv, at(10_000), at(90_000), &back).await.unwrap(),
        "not since the cutoff"
    );
    assert!(!store.came_back(log, &srv, at(9_000), at(30_000), &back).await.unwrap(), "another time offline");
    assert!(store.came_back(log, &srv, at(10_000), at(30_000), &back).await.unwrap());
    assert!(!store.came_back(log, &srv, at(10_000), at(30_000), &back).await.unwrap(), "told once");
    assert_eq!(told_since(store, "srv_1").await, None);
    assert!(store.went_offline(log, &srv, at(90_000), &word(150_000, "offline again")).await.unwrap());
    assert_eq!(said(log).await, ["offline", "back", "offline again"]);
}

/// A retired server is out of the pool: its going quiet is never told, whether it was buried before its agent
/// called or retired after draining.
pub async fn never_tells_a_team_its_retired_server_went_offline<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let word = word(10_000_000, "offline");
    assert!(store.bury(&server("srv_9"), &ours(), at(5)).await.unwrap());
    assert!(!store.went_offline(log, &server("srv_9"), at(0), &word).await.unwrap());
    called(store, "srv_1", 10).await;
    called(store, "srv_2", 10).await;
    assert!(store.stand(&server("srv_2"), Standing::Active, Standing::Draining, true).await.unwrap());
    assert!(store.retire(&server("srv_2")).await.unwrap());
    assert!(!store.went_offline(log, &server("srv_2"), at(10), &word).await.unwrap());
    assert!(!store.failed(log, &server("srv_2"), at(10), &word).await.unwrap());
    assert!(said(log).await.is_empty());
    assert!(store.went_offline(log, &server("srv_1"), at(10), &word).await.unwrap());
}

/// A failover that moved the server's apps tells its team it went offline then: the call its failure was judged by is
/// kept, whatever its agent has done since; once (decision 0177).
pub async fn tells_a_team_once_its_failed_server_went_offline<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let srv = server("srv_1");
    called(store, "srv_1", 10_000).await;
    called(store, "srv_1", 45_000).await;
    let word = word(46_000, "offline");
    assert!(store.failed(log, &srv, at(10_000), &word).await.unwrap(), "though it called since");
    assert!(!store.failed(log, &srv, at(10_000), &word).await.unwrap(), "told once");
    assert!(!store.went_offline(log, &srv, at(45_000), &word).await.unwrap(), "and no look tells it again");
    assert_eq!(told_since(store, "srv_1").await, Some(at(10_000)));
    assert_eq!(said(log).await, ["offline"]);
    assert!(!store.failed(log, &server("srv_none"), at(5), &word).await.unwrap(), "no such server");
}

/// A server told offline is back only once its agent has called since the call it was told offline after: a failover
/// tells it before its minute is up, and the minute alone says nothing (`ServerOfflineMC.must-fail-minute.cfg`).
pub async fn never_tells_a_team_its_server_is_back_before_it_calls_again<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let srv = server("srv_1");
    called(store, "srv_1", 10_000).await;
    assert!(store.failed(log, &srv, at(10_000), &word(41_000, "offline")).await.unwrap());
    let back = word(51_000, "back");
    assert!(!store.came_back(log, &srv, at(10_000), at(0), &back).await.unwrap(), "it has not called since");
    called(store, "srv_1", 50_000).await;
    assert!(store.came_back(log, &srv, at(10_000), at(0), &back).await.unwrap());
    assert_eq!(told_since(store, "srv_1").await, None);
}

/// The change and its word are kept both or neither (`ServerOfflineMC.must-fail-split.cfg`): where the word cannot be
/// written, the server stays as it was, its team told nothing, and the next look tells it.
pub async fn changes_nothing_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let srv = server("srv_1");
    confirmed(log).await;
    called(store, "srv_1", 10_000).await;
    let lost = unwritable(70_000, "offline");
    store.went_offline(log, &srv, at(10_000), &lost).await.unwrap_err();
    store.failed(log, &srv, at(10_000), &lost).await.unwrap_err();
    assert_eq!(told_since(store, "srv_1").await, None);
    assert!(said(log).await.is_empty(), "nothing of a word that was not kept whole");
    assert!(store.went_offline(log, &srv, at(10_000), &word(100_000, "offline")).await.unwrap());
    called(store, "srv_1", 130_000).await;
    let lost = unwritable(131_000, "back");
    store.came_back(log, &srv, at(10_000), at(70_000), &lost).await.unwrap_err();
    assert_eq!(told_since(store, "srv_1").await, Some(at(10_000)));
    assert!(store.came_back(log, &srv, at(10_000), at(70_000), &word(160_000, "back")).await.unwrap());
    assert_eq!(said(log).await, ["offline", "back"]);
}

/// `srv_1` offline, told at `ms`, its mail due ten minutes after its last call.
fn offline_word(last: u64, ms: u64) -> Word {
    let alert = entry(ms, "srv_1 went offline, mailed");
    Word { entry: entry(ms, "srv_1 went offline"), mail: Mail::From { alert, due: at(last + 600_000) } }
}

/// `srv_1` back, told at `ms`: the end of its outage since `since`.
fn back_word(since: u64, ms: u64) -> Word {
    let (begins, incident) = ("srv_1 went offline".to_owned(), "server:srv_1".to_owned());
    let alert = Some(entry(ms, "srv_1 is back, mailed"));
    let end = EndOf { begins, incident, since: at(since), alert, due: at(ms) };
    Word { entry: entry(ms, "srv_1 is back"), mail: Mail::End(end) }
}

/// The alert waits until it is due, the entry does not; the end of what nobody was mailed takes the alert back and
/// mails nothing (decision 0196).
pub async fn takes_back_the_mail_of_what_ended_before_it_was_sent<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let srv = server("srv_1");
    confirmed(log).await;
    called(store, "srv_1", 10_000).await;
    assert!(store.went_offline(log, &srv, at(10_000), &offline_word(10_000, 70_000)).await.unwrap());
    assert!(mailed_by(log, 609_999).await.is_empty(), "it waits");
    called(store, "srv_1", 100_000).await;
    let back = back_word(10_000, 101_000);
    assert!(store.came_back(log, &srv, at(10_000), at(40_000), &back).await.unwrap());
    assert!(mailed_by(log, 700_000).await.is_empty(), "taken back, and there is no end to mail");
    assert_eq!(said(log).await, ["srv_1 went offline", "srv_1 is back"], "the log says each as it is told");
}

/// The end of what the team was mailed is mailed (decision 0196).
pub async fn mails_the_end_of_what_was_mailed<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let srv = server("srv_1");
    confirmed(log).await;
    called(store, "srv_1", 100_000).await;
    assert!(store.went_offline(log, &srv, at(100_000), &offline_word(100_000, 160_000)).await.unwrap());
    let sent = log.claim_alerts(at(700_000), Duration::from_secs(60), 10).await.unwrap();
    assert_eq!(sent[0].entry.what, "srv_1 went offline, mailed");
    let ops = EmailAddress::parse("ops@example.com").unwrap();
    assert!(log.mailed(&sent[0], &ops, at(700_001)).await.unwrap());
    log.note_incident(&ours(), "server:srv_1", at(700_001)).await.unwrap();
    called(store, "srv_1", 800_000).await;
    let back = back_word(100_000, 801_000);
    assert!(store.came_back(log, &srv, at(100_000), at(740_000), &back).await.unwrap());
    let after = mailed_by(log, 801_000).await;
    assert!(after.contains(&"srv_1 is back, mailed".to_owned()), "{after:?}");
    assert_eq!(said(log).await, ["srv_1 went offline", "srv_1 is back"]);
}

#[macro_export]
macro_rules! tells_of_servers_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_servers_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_servers_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_servers_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_servers_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_servers_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_servers; $($how)+;
            tells_a_team_once_its_server_goes_offline,
            tells_nothing_of_what_did_not_change,
            tells_a_team_once_its_server_is_back,
            never_tells_a_team_its_retired_server_went_offline,
            tells_a_team_once_its_failed_server_went_offline,
            never_tells_a_team_its_server_is_back_before_it_calls_again,
            changes_nothing_when_the_word_cannot_be_written,
            takes_back_the_mail_of_what_ended_before_it_was_sent,
            mails_the_end_of_what_was_mailed,
            a_server_that_starts_or_stops_draining_has_its_entry_right_after_it,
            a_server_that_may_not_stand_so_tells_nobody,
            of_two_callers_at_once_one_alone_has_the_server_drain_and_tells,
            a_server_stands_as_it_did_when_the_word_cannot_be_written,
            a_server_given_up_on_has_its_entry_right_after_it,
            a_server_that_has_a_record_is_not_given_up_on_and_tells_nobody,
            of_two_callers_at_once_one_alone_gives_up_on_the_server_and_tells,
            a_server_has_no_record_when_the_word_cannot_be_written);
    };
}
