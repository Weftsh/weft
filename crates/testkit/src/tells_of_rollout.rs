//! The `TellsOfRollout` contract (decision 0069, `specs/tla/RolloutTold.tla`):
//! `weft_testkit::tells_of_rollout_contract!(((rollouts, activity), guard))`, or `(async make(), run)`, the agent rollout
//! and the activity log of one store.

use weft_domain::{Rollout, ServerId};
use weft_ports::{ActivityStore, AlertStore, TellsOfRollout, Word};

use super::server_store::{ours, server};
use super::tells_of_servers::{confirmed, entry, mailed_by, said, unwritable};

const RELEASE: &str = "1.4.0";

fn srv() -> ServerId {
    server("srv_1")
}

/// A rollout whose one server took the release and called in on it.
fn runs_it() -> Rollout {
    let mut rollout = Rollout::new(RELEASE, 500);
    rollout.took((&srv(), &ours()), "1.3.0", 1_000);
    rollout.heard(&srv(), RELEASE, None, 1_030);
    rollout
}

/// The same once that server has said that the release broke an app of its.
fn broke(rollout: &Rollout) -> Rollout {
    let mut rollout = rollout.clone();
    assert!(rollout.silent(&srv(), RELEASE, (RELEASE, 1), 1_700));
    rollout
}

fn word(ms: u64, what: &str) -> Word {
    Word::mailed(entry(ms, what))
}

/// Two control planes that read the same rollout, in which the server is healthy, each save it with their word.
pub async fn of_two_saves_from_the_same_read_one_alone_tells<S, A>((store, log): &(S, A))
where
    S: TellsOfRollout<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let read = store.save(&runs_it(), None).await.unwrap();
    let broken = broke(&runs_it());
    let saved = store.save_telling(log, &broken, read, &word(10, "first")).await.unwrap();
    assert!(saved > read, "{saved:?}");
    assert_eq!(store.save_telling(log, &broken, read, &word(11, "second")).await.unwrap(), None);
    assert_eq!(store.current().await.unwrap(), saved.map(|at| (broken, at)));
    assert_eq!(said(log).await, ["first"]);
    assert_eq!(mailed_by(log, 11).await, ["first"], "mailed at once");
}

/// So that the server's next claim finds it healthy, and tells of it.
pub async fn changes_nothing_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfRollout<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let read = store.save(&runs_it(), None).await.unwrap();
    let broken = broke(&runs_it());
    store.save_telling(log, &broken, read, &unwritable(10, "lost")).await.unwrap_err();
    assert_eq!(store.current().await.unwrap(), read.map(|at| (runs_it(), at)), "as it was");
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    assert!(store.save_telling(log, &broken, read, &word(11, "told")).await.unwrap().is_some());
    assert_eq!(said(log).await, ["told"]);
    assert_eq!(mailed_by(log, 11).await, ["told"]);
}

/// The first save of all is one too.
pub async fn tells_with_a_first_save_unless_one_was_kept<S, A>((store, log): &(S, A))
where
    S: TellsOfRollout<A>,
    A: ActivityStore + AlertStore,
{
    let broken = broke(&runs_it());
    assert!(store.save_telling(log, &broken, None, &word(10, "first")).await.unwrap().is_some());
    assert_eq!(store.save_telling(log, &broken, None, &word(11, "second")).await.unwrap(), None);
    assert_eq!(said(log).await, ["first"]);
}

#[macro_export]
macro_rules! tells_of_rollout_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_rollout_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_rollout_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_rollout_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_rollout_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_rollout_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_rollout; $($how)+;
            of_two_saves_from_the_same_read_one_alone_tells,
            changes_nothing_when_the_word_cannot_be_written,
            tells_with_a_first_save_unless_one_was_kept);
    };
}
