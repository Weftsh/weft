//! The `TellsOfMoves` contract's cases of an app that starts elsewhere than on its failed server, and of the move that ends
//! with it (`specs/tla/StepTold.tla`; what fails over, and when, is `specs/tla/ServerFailover.tla`'s).

use weft_domain::{AgentReport, MoveEvent, MoveId, MovePhase, Placement};
use weft_ports::{
    ActivityStore, AlertStore, FailedApp, MoveStore, ServerStore, ServerStoreError, TellsOfMoves, Word,
};

use super::{at, confirmed, mov, said, stands, switched, unwritable, word};
use crate::server_store::{ours, server};
use crate::{HOSTILE, HOSTILE_KEPT, all_at_once};

/// shop on srv_2 by a move that has switched, srv_2 then quiet since 1, and srv_3 calling at 100 with 4096 MB.
async fn caught(store: &(impl ServerStore + MoveStore)) -> Placement {
    switched(store).await;
    let report = AgentReport::new("0.1.0", Some(4096));
    assert!(store.seen(&server("srv_3"), &ours(), &report, at(100)).await.unwrap());
    store.placements().await.unwrap().remove(0)
}

/// `app` failed over to srv_3 at 101 with `memory_mb`, by a control plane that read `stopped` as the move it ends, for
/// what srv_2's router said.
async fn fails_over<S: TellsOfMoves<A>, A>(
    (store, log): &(S, A),
    (app, memory_mb): (&Placement, u64),
    word: &Word,
    stopped: Option<(&str, &Word)>,
) -> Result<bool, ServerStoreError> {
    let (to, now) = (server("srv_3"), at(101));
    let failed = FailedApp { app, to: &to, memory_mb, cutoff: at(50), now, why: HOSTILE };
    let stopped = stopped.map(|(id, word)| (MoveId::parse(id).unwrap(), word));
    store.fail_over_telling(log, failed, word, stopped.as_ref().map(|(id, word)| (id, *word))).await
}

/// `StepToldMC.must-fail-split.cfg`, of the step with two entries.
pub async fn a_failover_that_ends_a_move_has_both_entries_right_after_it<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    let (started, stopped) = (word(101, "shop started"), word(101, "its move stopped"));
    assert!(fails_over(both, (&shop, 512), &started, Some(("mov_1", &stopped))).await.unwrap());
    assert_eq!(said(log).await, ["its move stopped", "shop started"], "the move first");
    let (moving, home) = stands(store).await;
    let ended = (moving.phase, moving.changed_at, moving.why.as_deref());
    assert_eq!((ended, home), ((MovePhase::Cancelled, at(101), Some(HOSTILE_KEPT)), server("srv_3")));
}

pub async fn a_failover_that_ends_no_move_writes_the_apps_entry_alone<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    for event in [MoveEvent::Start, MoveEvent::End] {
        assert!(store.advance(&mov(), event, at(9), None).await.unwrap());
    }
    let (done, _) = stands(store).await;
    let (started, stopped) = (word(101, "shop started"), word(101, "its move stopped"));
    assert!(fails_over(both, (&shop, 512), &started, Some(("mov_1", &stopped))).await.unwrap());
    assert_eq!(said(log).await, ["shop started"], "the move was over by itself");
    assert_eq!(stands(store).await, (done, server("srv_3")));
}

/// `StepToldMC.must-fail-blind.cfg`, by the rules of `MoveStore::fail_over`; and a move nobody read, which would end
/// with nobody told.
pub async fn a_failover_that_is_not_taken_writes_nothing<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    let as_it_was = stands(store).await;
    let elsewhere = Placement { server: server("srv_1"), ..shop.clone() };
    let word = word(101, "untrue");
    let refused = async |app: &Placement, memory_mb: u64, stopped: Option<&str>, why: &str| {
        let took = fails_over(both, (app, memory_mb), &word, stopped.map(|id| (id, &word))).await;
        assert!(!took.unwrap(), "{why}");
        assert!(said(log).await.is_empty(), "{why}");
        assert_eq!(stands(store).await, as_it_was, "{why}");
    };
    refused(&shop, 8192, Some("mov_1"), "no room on srv_3").await;
    refused(&elsewhere, 512, Some("mov_1"), "shop is not on srv_1").await;
    refused(&shop, 512, None, "it would end mov_1, which has no word").await;
    refused(&shop, 512, Some("mov_9"), "the word is another move's").await;
    let report = AgentReport::new("0.1.0", Some(4096));
    assert!(store.seen(&server("srv_2"), &ours(), &report, at(60)).await.unwrap());
    refused(&shop, 512, Some("mov_1"), "srv_2 has called again").await;
}

pub async fn of_two_control_planes_failing_over_at_once_one_alone_tells<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let shop = caught(&both.0).await;
    let words = [word(101, "first"), word(101, "second")];
    let calls =
        words.iter().map(async |word| fails_over(both, (&shop, 512), word, Some(("mov_1", word))).await);
    let took: Vec<bool> = all_at_once(calls.collect()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(took.iter().filter(|took| **took).count(), 1, "{took:?}");
    let one = if took[0] { "first" } else { "second" };
    assert_eq!(said(&both.1).await, [one, one], "of the move and of the app");
}

/// So that the next pass finds the app still to be started elsewhere, and tells of it.
pub async fn an_app_stays_when_a_word_of_its_failover_cannot_be_written<S, A>(both: &(S, A))
where
    S: ServerStore + TellsOfMoves<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    let shop = caught(store).await;
    confirmed(log).await;
    let as_it_was = stands(store).await;
    let (mut told, lost) = (word(101, "told"), unwritable(101, "lost"));
    for (started, stopped) in [(&lost, &told), (&told, &lost)] {
        fails_over(both, (&shop, 512), started, Some(("mov_1", stopped))).await.unwrap_err();
        assert_eq!(stands(store).await, as_it_was, "neither the move nor its app's place");
        assert!(said(log).await.is_empty(), "nor the word that could be written");
    }
    told.entry.why = HOSTILE.to_owned();
    assert!(fails_over(both, (&shop, 512), &told, Some(("mov_1", &told))).await.unwrap());
    assert_eq!(said(log).await, ["told", "told"]);
}
