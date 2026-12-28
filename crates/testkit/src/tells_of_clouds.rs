//! The `TellsOfClouds` contract (`specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_clouds_contract!(((clouds, activity), guard))`, or `(async make(), run)`, the cloud servers and
//! the activity log of one store. It looks in the log right after the step, with no call in between: nothing may be left
//! to its caller.

use weft_domain::{CloudKind, CloudServer, MachineId};
use weft_ports::{ActivityStore, AlertStore, CloudStore, CloudStoreError, TellsOfClouds, Word};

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

/// The machine the provider made for `srv_a`.
fn machine() -> MachineId {
    made().machine.unwrap()
}

/// `srv_a`'s machine filled in, told of by `word`.
async fn recorded<A>(store: &impl TellsOfClouds<A>, log: &A, word: &Word) -> Result<bool, CloudStoreError> {
    store.created_telling(log, &ours(), &id("srv_a"), &machine(), word).await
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

/// `StepToldMC.must-fail-split.cfg`.
pub async fn a_server_made_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    a_place(store).await;
    confirmed(log).await;
    assert!(recorded(store, log, &Word::mailed(entry(7, "added"))).await.unwrap());
    assert_eq!(said(log).await, ["added"]);
    assert_eq!(mailed_by(log, 7).await, ["added"], "and its mail");
    assert_eq!(kept(store).await, [made()], "its machine is kept");
}

/// `StepToldMC.must-fail-split.cfg`, of a place given back and of a server that was destroyed.
pub async fn a_server_freed_or_forgotten_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let (team, srv) = (ours(), id("srv_a"));
    confirmed(log).await;
    a_place(store).await;
    assert!(store.freed_telling(log, &team, &srv, &Word::mailed(entry(7, "freed"))).await.unwrap());
    assert_eq!(said(log).await, ["freed"]);
    assert!(kept(store).await.is_empty());
    store.created(made()).await.unwrap();
    assert!(store.forget_telling(log, &team, &srv, &Word::mailed(entry(7, "destroyed"))).await.unwrap());
    assert_eq!(said(log).await, ["freed", "destroyed"]);
    assert_eq!(mailed_by(log, 7).await, ["freed", "destroyed"], "and their mail");
    assert!(kept(store).await.is_empty(), "all that `forget` does");
}

/// `StepToldMC.must-fail-blind.cfg`, and `ServerTold`'s `NeverTwice`: a list read before the server was destroyed never
/// brings it back.
pub async fn a_server_with_no_place_or_a_machine_is_not_made_again<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let srv = id("srv_a");
    assert!(!recorded(store, log, &word(7, "no row")).await.unwrap());
    assert!(kept(store).await.is_empty(), "and none is made");
    a_place(store).await;
    assert!(
        !store.created_telling(log, &theirs(), &srv, &machine(), &word(7, "another team's")).await.unwrap()
    );
    assert_eq!(kept(store).await, [unmade()]);
    store.created(made()).await.unwrap();
    let other = MachineId::parse("m-other").unwrap();
    assert!(
        !store.created_telling(log, &ours(), &srv, &other, &word(7, "it has its machine")).await.unwrap()
    );
    assert_eq!(kept(store).await, [made()]);
    assert!(said(log).await.is_empty());
}

/// `StepToldMC.must-fail-blind.cfg`, and `ServerTold`'s `NeverUntrue`: a server that was recorded is never freed.
pub async fn a_server_that_may_not_be_freed_tells_nobody<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let srv = id("srv_a");
    assert!(!store.freed_telling(log, &ours(), &srv, &word(7, "no row")).await.unwrap());
    a_place(store).await;
    assert!(!store.freed_telling(log, &theirs(), &srv, &word(7, "another team's")).await.unwrap());
    assert_eq!(kept(store).await, [unmade()]);
    store.created(made()).await.unwrap();
    assert!(!store.freed_telling(log, &ours(), &srv, &word(7, "it has its machine")).await.unwrap());
    assert_eq!(kept(store).await, [made()]);
    assert!(said(log).await.is_empty());
}

/// `StepToldMC.must-fail-blind.cfg`, of a server that was destroyed.
pub async fn a_server_that_is_not_forgotten_tells_nobody<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let srv = id("srv_a");
    store.created(made()).await.unwrap();
    assert!(!store.forget_telling(log, &theirs(), &srv, &word(7, "another team's")).await.unwrap());
    assert_eq!(kept(store).await, [made()]);
    assert!(store.forget(&ours(), &srv).await.unwrap());
    assert!(!store.forget_telling(log, &ours(), &srv, &word(7, "gone already")).await.unwrap());
    assert!(said(log).await.is_empty());
}

/// Which of two callers was told yes, the other told no.
fn one_told(took: &[bool]) -> &'static str {
    assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
    if took[0] { "first" } else { "second" }
}

pub async fn of_two_callers_at_once_one_alone_changes_the_server_and_tells<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let (team, srv, words) = (ours(), id("srv_a"), [word(7, "first"), word(7, "second")]);
    a_place(store).await;
    let calls = words.iter().map(async |word| recorded(store, log, word).await.unwrap());
    let recorded = one_told(&all_at_once(calls.collect()).await);
    assert_eq!((said(log).await, kept(store).await), (vec![recorded.to_owned()], vec![made()]));
    let calls = words.iter().map(async |word| store.forget_telling(log, &team, &srv, word).await.unwrap());
    let forgot = one_told(&all_at_once(calls.collect()).await);
    assert_eq!(said(log).await, [recorded, forgot]);
    a_place(store).await;
    let calls = words.iter().map(async |word| store.freed_telling(log, &team, &srv, word).await.unwrap());
    let freed = one_told(&all_at_once(calls.collect()).await);
    assert_eq!(said(log).await, [recorded, forgot, freed]);
    assert!(kept(store).await.is_empty());
}

/// One control plane finds the server in its list and another does not: whichever comes first, it is told of as found or as
/// freed, never both.
pub async fn of_one_that_records_and_one_that_frees_at_once_one_alone_tells<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    a_place(store).await;
    let calls = [true, false].map(async |finds| match finds {
        true => recorded(store, log, &word(7, "first")).await.unwrap(),
        false => store.freed_telling(log, &ours(), &id("srv_a"), &word(7, "second")).await.unwrap(),
    });
    let one = one_told(&all_at_once(calls.into()).await);
    assert_eq!(said(log).await, [one]);
    assert_eq!(kept(store).await, if one == "first" { vec![made()] } else { Vec::new() });
}

/// So that the next look finds the step still to be taken, and tells of it.
pub async fn a_server_stays_as_it_was_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let (team, srv, lost) = (ours(), id("srv_a"), unwritable(7, "lost"));
    confirmed(log).await;
    a_place(store).await;
    recorded(store, log, &lost).await.unwrap_err();
    assert_eq!(kept(store).await, [unmade()]);
    assert!(recorded(store, log, &word(8, "added")).await.unwrap());
    store.forget_telling(log, &team, &srv, &lost).await.unwrap_err();
    assert_eq!(kept(store).await, [made()]);
    assert!(store.forget_telling(log, &team, &srv, &word(9, "destroyed")).await.unwrap());
    assert_eq!(said(log).await, ["added", "destroyed"], "no half of a word is kept");
}

/// As above, of a place given back.
pub async fn a_place_stays_kept_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfClouds<A>,
    A: ActivityStore + AlertStore,
{
    let (team, srv) = (ours(), id("srv_a"));
    confirmed(log).await;
    a_place(store).await;
    store.freed_telling(log, &team, &srv, &unwritable(7, "lost")).await.unwrap_err();
    assert_eq!(kept(store).await, [unmade()]);
    assert!(store.freed_telling(log, &team, &srv, &word(8, "freed")).await.unwrap());
    assert!(kept(store).await.is_empty());
    assert_eq!(said(log).await, ["freed"], "no half of a word is kept");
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
            a_server_freed_or_forgotten_has_its_entry_right_after_it,
            a_server_with_no_place_or_a_machine_is_not_made_again,
            a_server_that_may_not_be_freed_tells_nobody,
            a_server_that_is_not_forgotten_tells_nobody,
            of_two_callers_at_once_one_alone_changes_the_server_and_tells,
            of_one_that_records_and_one_that_frees_at_once_one_alone_tells,
            a_server_stays_as_it_was_when_the_word_cannot_be_written,
            a_place_stays_kept_when_the_word_cannot_be_written);
    };
}
