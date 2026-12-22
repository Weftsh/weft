//! The `TellsOfThePool` contract (decisions 0071, 0177 and 0178):
//! `weft_testkit::tells_of_the_pool_contract!(((servers, activity), guard))`, or `(async make(), run)`, the pool and the
//! activity log of one store. What a step does is `move_store`'s and `spread_store`'s to say, as the plain methods take
//! the same steps: here, that it is kept with its words, or not at all.

use weft_domain::{
    AgentReport, EnvTarget, Move, MoveEvent, MoveId, MovePhase, Placement, ProjectId, Spread, SpreadEvent,
    SpreadPhase, Standing, Timestamp,
};
use weft_ports::{ActivityStore, AlertStore, PoolStep, Stepped, TellsOfThePool, Word};

use crate::move_store::booking;
use crate::server_store::{ours, server};
use crate::tells_of_servers::{confirmed, said, unwritable, word};

/// Agents that last called at this time or before are quiet; those that called after it are calling.
const CUTOFF: Timestamp = at(50);

const fn at(ms: u64) -> Timestamp {
    Timestamp::from_millis(ms)
}

fn id(text: &str) -> MoveId {
    MoveId::parse(text).unwrap()
}

fn spread_of(name: &str, to: &str) -> Spread {
    let (project, server, phase) = (ProjectId::parse(name).unwrap(), server(to), SpreadPhase::Starting);
    Spread { team: ours(), project, server, memory_mb: 512, phase, made_at: at(5), left_at: None }
}

fn app(project: &str, on: &str) -> Placement {
    Placement {
        project: ProjectId::parse(project).unwrap(),
        environment: EnvTarget::Production,
        server: server(on),
        memory_mb: 512,
        placed_at: at(2),
    }
}

/// `shop` placed on srv_1 and `blog` on srv_3, with srv_2 beside them; every agent calls but srv_3's, quiet since 10.
async fn pool<A>(store: &impl TellsOfThePool<A>) {
    for (id, called) in [("srv_1", 100), ("srv_2", 100), ("srv_3", 10)] {
        store.seen(&server(id), &ours(), &AgentReport::new("0.1.0", Some(4096)), at(called)).await.unwrap();
    }
    for (project, on) in [("shop", "srv_1"), ("blog", "srv_3")] {
        assert!(store.place(app(project, on)).await.unwrap().is_some());
    }
}

/// All a step may change: how each server stands, where each app is placed, the moves in flight and the spreads.
type Seen = (Vec<Standing>, Vec<Placement>, Vec<Move>, Vec<Spread>);

async fn seen<A>(store: &impl TellsOfThePool<A>) -> Seen {
    let servers = store.list(&ours()).await.unwrap();
    let standings = servers.into_iter().map(|record| record.standing).collect();
    let (placements, moving) = (store.placements().await.unwrap(), store.moving().await.unwrap());
    (standings, placements, moving, store.spreads().await.unwrap())
}

/// Takes `step`, which tells of itself in `words`.
async fn steps<A>(
    (store, log): &(impl TellsOfThePool<A>, A),
    step: PoolStep<'_>,
    words: &[&str],
) -> Option<Stepped> {
    let words: Vec<Word> = words.iter().map(|what| word(7, what)).collect();
    store.step(log, step, &|_| words.clone()).await.unwrap()
}

/// A step is taken with every word of it, in their order, and one the store refuses tells nothing.
pub async fn takes_a_step_with_its_words_and_tells_nothing_of_one_refused<S, A>(both: &(S, A))
where
    S: TellsOfThePool<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    let srv_1 = server("srv_1");
    let drain = PoolStep::Drain { server: &srv_1, keep_one_active: true, first: None };
    assert_eq!(steps(both, drain, &["draining srv_1", "and why"]).await, Some(Stepped::default()));
    assert_eq!(steps(both, drain, &["draining srv_1 again"]).await, None, "it drains already");
    let moving = booking("mov_1", "shop", "srv_1", "srv_2", 5);
    let booked = steps(both, PoolStep::Book(&moving), &["moving shop"]).await;
    assert!(booked.is_some_and(|stepped| stepped.booked));
    assert_eq!(steps(both, PoolStep::Book(&moving), &["moving shop again"]).await, None);
    let (ends, now) = (id("mov_1"), at(8));
    let end = PoolStep::Advance { id: &ends, event: MoveEvent::End, now };
    assert_eq!(steps(both, end, &["moved shop"]).await, None, "it has not begun");
    let stage = PoolStep::Advance { id: &ends, event: MoveEvent::Stage, now };
    assert!(steps(both, stage, &["staged shop"]).await.is_some());
    assert_eq!(said(log).await, ["draining srv_1", "and why", "moving shop", "staged shop"]);
    assert_eq!(store.moving().await.unwrap()[0].phase, MovePhase::Staged);
}

/// A drain books the first app off the server in the same step, or drains without it when it may not be booked.
pub async fn drains_and_books_the_first_app_off_in_one_step<S, A>(both: &(S, A))
where
    S: TellsOfThePool<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    let told = |stepped: &Stepped| vec![word(7, if stepped.booked { "moving" } else { "waiting" })];
    let (first, elsewhere) =
        (booking("mov_1", "shop", "srv_1", "srv_2", 5), booking("mov_2", "blog", "srv_3", "srv_1", 5));
    for (from, first, booked) in [("srv_1", &first, true), ("srv_3", &elsewhere, false)] {
        let step = PoolStep::Drain { server: &server(from), keep_one_active: true, first: Some(first) };
        let stepped = store.step(log, step, &told).await.unwrap().unwrap();
        assert_eq!(stepped.booked, booked, "off {from}");
    }
    assert_eq!(said(log).await, ["moving", "waiting"], "srv_1 takes no app while it drains");
    let (standings, _, moving, _) = seen(store).await;
    assert_eq!(standings, [Standing::Draining, Standing::Active, Standing::Draining]);
    assert_eq!(moving.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["mov_1"]);
}

/// A move is cancelled and its server's drain ended in one step, where it was draining.
pub async fn cancels_a_move_and_ends_its_drain_in_one_step<S, A>(both: &(S, A))
where
    S: TellsOfThePool<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    let (srv_1, moving) = (server("srv_1"), id("mov_1"));
    let told =
        |stepped: &Stepped| vec![word(7, if stepped.takes_apps_again { "takes apps" } else { "stands" })];
    let cancel = PoolStep::Cancel { id: &moving, now: at(9), why: Some("no build"), undrain: Some(&srv_1) };
    assert_eq!(store.step(log, cancel, &told).await.unwrap(), None, "no such move");
    for (drained, name) in [(false, "mov_1"), (true, "mov_2")] {
        let (first, moving) = (booking(name, "shop", "srv_1", "srv_2", 5), id(name));
        let step = match drained {
            true => PoolStep::Drain { server: &srv_1, keep_one_active: true, first: Some(&first) },
            false => PoolStep::Book(&first),
        };
        assert!(steps(both, step, &[]).await.unwrap().booked);
        let cancel =
            PoolStep::Cancel { id: &moving, now: at(9), why: Some("no build"), undrain: Some(&srv_1) };
        let stepped = store.step(log, cancel, &told).await.unwrap().unwrap();
        assert_eq!(stepped.takes_apps_again, drained);
        let ended = store.find_move(&moving).await.unwrap().unwrap();
        assert_eq!((ended.phase, ended.why.as_deref()), (MovePhase::Cancelled, Some("no build")));
    }
    assert_eq!(said(log).await, ["stands", "takes apps"]);
    assert_eq!(seen(store).await.0, [Standing::Active; 3]);
}

/// A failover's words name the moves it ended, as the store ended them.
pub async fn says_which_moves_a_failover_ended<S, A>(both: &(S, A))
where
    S: TellsOfThePool<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    let moving = id("mov_1");
    let to_srv_3 = booking("mov_1", "shop", "srv_1", "srv_3", 5);
    assert!(steps(both, PoolStep::Book(&to_srv_3), &[]).await.is_some());
    for event in [MoveEvent::Stage, MoveEvent::Switch] {
        assert!(steps(both, PoolStep::Advance { id: &moving, event, now: at(6) }, &[]).await.is_some());
    }
    let (from, to) = (app("shop", "srv_3"), server("srv_2"));
    let over = PoolStep::FailOver { app: &from, to: &to, cutoff: CUTOFF, now: at(101), why: "srv_3 failed" };
    let told = |stepped: &Stepped| {
        let caught = stepped.caught.iter().map(|m| word(7, &format!("stopped {} to {}", m.id, m.to)));
        caught.chain([word(7, "started shop")]).collect()
    };
    let stepped = store.step(log, over, &told).await.unwrap().unwrap();
    assert_eq!(stepped.caught[0].why.as_deref(), Some("srv_3 failed"));
    assert_eq!(store.step(log, over, &told).await.unwrap(), None, "started once");
    assert_eq!(said(log).await, ["stopped mov_1 to srv_3", "started shop"]);
}

/// The end of a quiet server's spreads names each of them, as the store had it.
pub async fn says_which_spreads_were_dropped<S, A>(both: &(S, A))
where
    S: TellsOfThePool<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    pool(store).await;
    let (srv_3, on_srv_3) = (server("srv_3"), spread_of("shop", "srv_3"));
    assert!(steps(both, PoolStep::Spread { spread: &on_srv_3, cutoff: at(5) }, &[]).await.is_some());
    let told = |stepped: &Stepped| {
        stepped.dropped.iter().map(|s| word(7, &format!("dropped {} on {}", s.project, s.server))).collect()
    };
    let drop = |cutoff| PoolStep::DropOn { server: &srv_3, cutoff };
    assert_eq!(store.step(log, drop(at(5)), &told).await.unwrap(), None, "its agent calls");
    assert_eq!(store.step(log, drop(CUTOFF), &told).await.unwrap().map(|s| s.dropped.len()), Some(1));
    assert_eq!(store.step(log, drop(CUTOFF), &told).await.unwrap(), None, "nothing is left there");
    assert_eq!(said(log).await, ["dropped shop on srv_3"]);
}

/// A spread's words know whether it is there yet: one that serves is, one that ended before it served is not.
pub async fn says_whether_a_spread_is_there_yet<S, A>(both: &(S, A))
where
    S: TellsOfThePool<A>,
    A: ActivityStore + AlertStore,
{
    pool(&both.0).await;
    let (project, srv_2, asked) =
        (ProjectId::parse("shop").unwrap(), server("srv_2"), spread_of("shop", "srv_2"));
    let step = |event| PoolStep::AdvanceSpread { project: &project, server: &srv_2, event };
    let end = [SpreadEvent::End];
    for events in [&end[..], &[SpreadEvent::Serve, SpreadEvent::End]] {
        assert!(
            steps(both, PoolStep::Spread { spread: &asked, cutoff: CUTOFF }, &["spread"]).await.is_some()
        );
        for (nth, event) in events.iter().enumerate() {
            let stepped = steps(both, step(*event), &["advanced"]).await.unwrap();
            assert_eq!(stepped.still_spread, events.len() > 1, "after {event:?}, {nth}");
        }
    }
    assert_eq!(steps(both, step(SpreadEvent::Serve), &["served"]).await, None, "it leaves");
    assert_eq!(said(&both.1).await, ["spread", "advanced", "spread", "advanced", "advanced"]);
}

/// Every step is kept with all its words or not at all: with one that cannot be written, the pool is as it was, the log
/// says nothing, and the same step is taken by whoever can tell of it.
pub async fn changes_nothing_when_a_word_cannot_be_written<S, A>(both: &(S, A))
where
    S: TellsOfThePool<A>,
    A: ActivityStore + AlertStore,
{
    let (store, log) = both;
    confirmed(log).await;
    pool(store).await;
    let (srv_1, srv_2, srv_3) = (server("srv_1"), server("srv_2"), server("srv_3"));
    let (never_called, team) = (server("srv_9"), ours());
    let (first, second) = (id("mov_1"), id("mov_2"));
    let off = booking("mov_1", "shop", "srv_1", "srv_2", 5);
    let again = booking("mov_2", "shop", "srv_1", "srv_2", 6);
    let (shop, blog) = (ProjectId::parse("shop").unwrap(), app("blog", "srv_3"));
    let (to_srv_2, to_srv_3) = (spread_of("shop", "srv_2"), spread_of("shop", "srv_3"));
    let (now, why) = (at(9), "srv_3 failed");
    let steps = [
        PoolStep::Drain { server: &srv_1, keep_one_active: true, first: Some(&off) },
        PoolStep::Advance { id: &first, event: MoveEvent::Stage, now },
        PoolStep::Cancel { id: &first, now, why: Some("no build"), undrain: Some(&srv_1) },
        PoolStep::Book(&again),
        PoolStep::Cancel { id: &second, now, why: None, undrain: None },
        PoolStep::Spread { spread: &to_srv_2, cutoff: CUTOFF },
        PoolStep::AdvanceSpread { project: &shop, server: &srv_2, event: SpreadEvent::Serve },
        PoolStep::Spread { spread: &to_srv_3, cutoff: at(5) },
        PoolStep::DropOn { server: &srv_3, cutoff: CUTOFF },
        PoolStep::FailOver { app: &blog, to: &srv_2, cutoff: CUTOFF, now, why },
        PoolStep::Stand {
            server: &srv_3,
            from: Standing::Active,
            to: Standing::Draining,
            keep_one_active: true,
        },
        PoolStep::Retire { server: &srv_3, drain: false },
        PoolStep::Bury { server: &never_called, team: &team, now },
    ];
    for step in &steps {
        let (before, told) = (seen(store).await, said(log).await);
        let lost = vec![word(8, "the first word"), unwritable(8, "the second")];
        store.step(log, *step, &|_| lost.clone()).await.unwrap_err();
        assert_eq!(seen(store).await, before, "nothing changed: {step:?}");
        assert_eq!(said(log).await, told, "nor was anything told: {step:?}");
        assert!(store.step(log, *step, &|_| vec![word(9, "told")]).await.unwrap().is_some(), "{step:?}");
        assert_ne!(seen(store).await, before, "{step:?}");
    }
    assert_eq!(said(log).await, ["told"; 13]);
}

#[macro_export]
macro_rules! tells_of_the_pool_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_the_pool_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_the_pool_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_the_pool_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_the_pool_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_the_pool_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_the_pool; $($how)+;
            takes_a_step_with_its_words_and_tells_nothing_of_one_refused,
            drains_and_books_the_first_app_off_in_one_step,
            cancels_a_move_and_ends_its_drain_in_one_step,
            says_which_moves_a_failover_ended,
            says_which_spreads_were_dropped,
            says_whether_a_spread_is_there_yet,
            changes_nothing_when_a_word_cannot_be_written);
    };
}
