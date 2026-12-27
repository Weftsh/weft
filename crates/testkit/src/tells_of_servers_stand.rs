//! The `TellsOfServers` contract's cases of a server that starts or stops draining (`specs/tla/StepTold.tla`). Each looks in
//! the log right after the step, with no call in between: nothing may be left to its caller.

use weft_domain::{
    AgentReport, EnvTarget, MoveCause, Placement, ProjectId, Spread, SpreadEvent, SpreadPhase, Standing,
};
use weft_ports::{ActivityStore, AlertStore, MoveStore, ServerStore, SpreadStore, TellsOfServers};

use super::{at, confirmed, said, unwritable, word};
use crate::all_at_once;
use crate::server_store::{ours, server};

/// srv_1 and srv_2 calling in, and what srv_1 serves beside its home on srv_2: shop, and docs, which only starts there.
async fn serves_two(store: &(impl ServerStore + SpreadStore)) {
    for id in ["srv_1", "srv_2"] {
        store.seen(&server(id), &ours(), &AgentReport::new("0.1.0", Some(4096)), at(10)).await.unwrap();
    }
    for name in ["docs", "shop"] {
        let (project, environment) = (ProjectId::parse(name).unwrap(), EnvTarget::Production);
        let (memory_mb, placed_at) = (512, at(11));
        let home = Placement { project, environment, server: server("srv_2"), memory_mb, placed_at };
        assert!(store.place(home).await.unwrap().is_some());
        let (project, server, phase) =
            (ProjectId::parse(name).unwrap(), server("srv_1"), SpreadPhase::Starting);
        let spread =
            Spread { team: ours(), project, server, memory_mb, phase, made_at: at(12), left_at: None };
        assert!(store.spread(spread, at(5)).await.unwrap());
    }
    let shop = ProjectId::parse("shop").unwrap();
    assert!(store.advance_spread(&shop, &server("srv_1"), SpreadEvent::Serve).await.unwrap());
}

/// How srv_1 stands, who drains it, and its spreads.
async fn standing(
    store: &(impl ServerStore + MoveStore + SpreadStore),
) -> (Standing, Option<MoveCause>, Vec<(String, SpreadPhase)>) {
    let all = store.list(&ours()).await.unwrap();
    let stands = all.into_iter().find(|r| r.id == server("srv_1")).unwrap().standing;
    let mut spreads: Vec<_> =
        store.spreads().await.unwrap().into_iter().map(|s| (s.project.to_string(), s.phase)).collect();
    spreads.sort_by(|a, b| a.0.cmp(&b.0));
    (stands, store.drained_by(&server("srv_1")).await.unwrap(), spreads)
}

/// `StepToldMC.must-fail-split.cfg`: nothing is left to the caller, and the step does all that `stand` does.
pub async fn a_server_that_starts_or_stops_draining_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    serves_two(store).await;
    let (srv, active, draining) = (server("srv_1"), Standing::Active, Standing::Draining);
    assert!(store.stand_telling(log, &srv, active, draining, true, &word(20, "drains")).await.unwrap());
    assert_eq!(said(log).await, ["drains"]);
    let leaving = vec![("shop".to_owned(), SpreadPhase::Leaving)];
    assert_eq!(standing(store).await, (draining, Some(MoveCause::Autoscaler), leaving.clone()));
    assert!(store.stand_telling(log, &srv, draining, active, true, &word(21, "stays")).await.unwrap());
    assert_eq!(said(log).await, ["drains", "stays"]);
    assert_eq!(standing(store).await, (active, None, leaving), "what left it goes on leaving");
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_server_that_may_not_stand_so_tells_nobody<S, A>((store, log): &(S, A))
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    serves_two(store).await;
    let (active, draining) = (Standing::Active, Standing::Draining);
    let refused = async |id: &str, from, to, autoscaler, why: &str| {
        let id = server(id);
        let stood = store.stand_telling(log, &id, from, to, autoscaler, &word(20, why)).await.unwrap();
        assert!(!stood, "{why}");
    };
    let as_it_was = standing(store).await;
    refused("srv_1", draining, active, false, "it does not drain").await;
    refused("srv_9", active, draining, false, "no such server").await;
    assert!(store.stand(&server("srv_2"), active, draining, false).await.unwrap());
    refused("srv_1", active, draining, true, "the team's last active server").await;
    assert_eq!(standing(store).await, as_it_was);
    refused("srv_2", draining, active, true, "a person's drain").await;
    assert!(said(log).await.is_empty());
}

pub async fn of_two_callers_at_once_one_alone_has_the_server_drain_and_tells<S, A>((store, log): &(S, A))
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    serves_two(store).await;
    let (srv, active, draining) = (server("srv_1"), Standing::Active, Standing::Draining);
    let words = [(false, word(20, "a person")), (true, word(20, "the autoscaler"))];
    let calls = words.iter().map(async |(autoscaler, word)| {
        store.stand_telling(log, &srv, active, draining, *autoscaler, word).await
    });
    let stood: Vec<bool> = all_at_once(calls.collect()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(stood.iter().filter(|stood| **stood).count(), 1, "{stood:?}");
    let (told, by) =
        if stood[0] { ("a person", MoveCause::Drain) } else { ("the autoscaler", MoveCause::Autoscaler) };
    assert_eq!((said(log).await, standing(store).await.1), (vec![told.to_owned()], Some(by)));
}

/// So that the next look finds it still to be done, and tells of it.
pub async fn a_server_stands_as_it_did_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    serves_two(store).await;
    confirmed(log).await;
    let srv = server("srv_1");
    for (from, to) in [(Standing::Active, Standing::Draining), (Standing::Draining, Standing::Active)] {
        let as_it_was = standing(store).await;
        store.stand_telling(log, &srv, from, to, false, &unwritable(20, "lost")).await.unwrap_err();
        assert_eq!(standing(store).await, as_it_was, "neither the server nor its spreads");
        assert!(store.stand_telling(log, &srv, from, to, false, &word(21, to.as_str())).await.unwrap());
    }
    assert_eq!(said(log).await, ["draining", "active"], "no half of a word is kept");
}
