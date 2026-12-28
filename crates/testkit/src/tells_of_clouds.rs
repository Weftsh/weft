//! The `TellsOfClouds` contract (`specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_clouds_contract!(((clouds, activity), guard))`, or `(async make(), run)`, the cloud servers and
//! the activity log of one store. It looks in the log right after the step, with no call in between: nothing may be left
//! to its caller.

use weft_domain::{CloudKind, CloudServer, MachineId};
use weft_ports::{ActivityStore, AlertStore, CloudStore, TellsOfClouds, Word};

use super::cloud_store::{allowing, id, ours, reserved, server, theirs};
use super::tells_of_servers::{confirmed, entry, mailed_by, said, unwritable, word};
use crate::all_at_once;

/// `srv_a` with its machine.
fn made() -> CloudServer {
    server("srv_a", CloudKind::Hetzner)
}

/// `srv_a` as a place is kept for it, before the provider has said which machine it is.
fn unmade() -> CloudServer {
    CloudServer { machine: None, ..made() }
}

/// A place kept for `srv_a` in the team's account.
async fn a_place(store: &impl CloudStore) {
    store.connect(allowing(CloudKind::Hetzner, 3)).await.unwrap();
    assert!(reserved(store, unmade()).await);
}

/// The team's servers.
async fn kept(store: &impl CloudStore) -> Vec<CloudServer> {
    store.servers(&ours()).await.unwrap()
}

/// `StepToldMC.must-fail-split.cfg`: a server with a place kept for it, and one with none.
pub async fn a_server_made_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    a_place(store).await;
    confirmed(log).await;
    assert!(store.created_telling(log, made(), &Word::mailed(entry(7, "added a"))).await.unwrap());
    assert_eq!(said(log).await, ["added a"]);
    assert_eq!(mailed_by(log, 7).await, ["added a"], "and its mail");
    assert_eq!(kept(store).await, [made()], "all that `created` does");
    let other = server("srv_b", CloudKind::Hetzner);
    assert!(store.created_telling(log, other.clone(), &word(8, "added b")).await.unwrap());
    assert_eq!(said(log).await, ["added a", "added b"]);
    assert_eq!(kept(store).await, [made(), other]);
}

/// `StepToldMC.must-fail-split.cfg`, of a server that is forgotten.
pub async fn a_server_forgotten_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    store.created(made()).await.unwrap();
    confirmed(log).await;
    let gone = Word::mailed(entry(7, "removed"));
    assert!(store.forget_telling(log, &ours(), &id("srv_a"), &gone).await.unwrap());
    assert_eq!(said(log).await, ["removed"]);
    assert_eq!(mailed_by(log, 7).await, ["removed"], "and its mail");
    assert!(kept(store).await.is_empty(), "all that `forget` does");
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_server_that_is_not_made_tells_nobody<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    a_place(store).await;
    let foreign = CloudServer { team: theirs(), ..made() };
    assert!(!store.created_telling(log, foreign, &word(7, "another team's")).await.unwrap());
    assert_eq!(kept(store).await, [unmade()]);
    store.created(made()).await.unwrap();
    let again = CloudServer { machine: MachineId::parse("m-other").ok(), ..made() };
    assert!(!store.created_telling(log, again, &word(7, "it has its machine")).await.unwrap());
    assert_eq!(kept(store).await, [made()]);
    assert!(said(log).await.is_empty());
}

/// `StepToldMC.must-fail-blind.cfg`, of a server that is forgotten.
pub async fn a_server_that_is_not_forgotten_tells_nobody<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    store.created(made()).await.unwrap();
    assert!(!store.forget_telling(log, &theirs(), &id("srv_a"), &word(7, "another team's")).await.unwrap());
    assert_eq!(kept(store).await, [made()]);
    assert!(store.forget(&ours(), &id("srv_a")).await.unwrap());
    assert!(!store.forget_telling(log, &ours(), &id("srv_a"), &word(7, "gone already")).await.unwrap());
    assert!(said(log).await.is_empty());
}

/// With a place kept for the server, with none, and as it is forgotten.
pub async fn of_two_callers_at_once_one_alone_makes_or_forgets_the_server_and_tells<S, A>(
    (store, log): &(S, A),
) where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let mut told: Vec<&str> = Vec::new();
    let words = [word(7, "first"), word(7, "second")];
    let one_told = |took: Vec<bool>| {
        assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
        if took[0] { "first" } else { "second" }
    };
    a_place(store).await;
    for _ in 0..2 {
        let calls = words.iter().map(async |word| store.created_telling(log, made(), word).await.unwrap());
        told.push(one_told(all_at_once(calls.collect()).await));
        assert_eq!(said(log).await, told);
        assert_eq!(kept(store).await, [made()]);
        let (team, srv) = (ours(), id("srv_a"));
        let calls =
            words.iter().map(async |word| store.forget_telling(log, &team, &srv, word).await.unwrap());
        told.push(one_told(all_at_once(calls.collect()).await));
        assert_eq!(said(log).await, told);
        assert!(kept(store).await.is_empty());
    }
}

/// So that the next look finds the step still to be taken, and tells of it.
pub async fn a_server_stays_as_it_was_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let lost = unwritable(7, "lost");
    confirmed(log).await;
    store.created_telling(log, made(), &lost).await.unwrap_err();
    assert!(kept(store).await.is_empty(), "no row where there was none");
    a_place(store).await;
    store.created_telling(log, made(), &lost).await.unwrap_err();
    assert_eq!(kept(store).await, [unmade()]);
    assert!(store.created_telling(log, made(), &word(8, "added")).await.unwrap());
    store.forget_telling(log, &ours(), &id("srv_a"), &lost).await.unwrap_err();
    assert_eq!(kept(store).await, [made()]);
    assert!(store.forget_telling(log, &ours(), &id("srv_a"), &word(9, "removed")).await.unwrap());
    assert!(kept(store).await.is_empty());
    assert_eq!(said(log).await, ["added", "removed"], "no half of a word is kept");
}

#[macro_export]
macro_rules! tells_of_clouds_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_clouds_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_clouds_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_clouds_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_clouds_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_clouds_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_clouds; $($how)+;
            a_server_made_has_its_entry_right_after_it,
            a_server_forgotten_has_its_entry_right_after_it,
            a_server_that_is_not_made_tells_nobody,
            a_server_that_is_not_forgotten_tells_nobody,
            of_two_callers_at_once_one_alone_makes_or_forgets_the_server_and_tells,
            a_server_stays_as_it_was_when_the_word_cannot_be_written);
    };
}
