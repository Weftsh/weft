//! The `TellsOfServers` contract's cases of a server given up on, whose agent never called in (`specs/tla/StepTold.tla`).
//! Each looks in the log right after the step, with no call in between: nothing may be left to its caller.

use weft_domain::{ServerRecord, Standing};
use weft_ports::{ActivityStore, AlertStore, ServerStore, TellsOfServers};

use super::{at, called, confirmed, said, unwritable, word};
use crate::all_at_once;
use crate::server_store::{ours, server};

async fn records(store: &impl ServerStore) -> Vec<ServerRecord> {
    store.list(&ours()).await.unwrap()
}

/// `StepToldMC.must-fail-split.cfg`: nothing is left to the caller, and the step does all that `bury` does.
pub async fn a_server_given_up_on_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let (told, plain) = (server("srv_1"), server("srv_2"));
    assert!(store.bury_telling(log, &told, &ours(), at(20), &word(20, "gave up")).await.unwrap());
    assert_eq!(said(log).await, ["gave up"]);
    assert!(store.retired(&told).await.unwrap());
    assert!(store.bury(&plain, &ours(), at(20)).await.unwrap());
    let all = records(store).await;
    let of = |id| all.iter().find(|record| &record.id == id).unwrap().clone();
    assert_eq!(of(&told), ServerRecord { id: told.clone(), ..of(&plain) }, "the record `bury` makes");
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_server_that_has_a_record_is_not_given_up_on_and_tells_nobody<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    called(store, "srv_1", 10).await;
    assert!(store.bury(&server("srv_2"), &ours(), at(11)).await.unwrap());
    let as_they_were = records(store).await;
    for (id, why) in [("srv_1", "its agent called in"), ("srv_2", "given up on before")] {
        let buried = store.bury_telling(log, &server(id), &ours(), at(20), &word(20, why)).await.unwrap();
        assert!(!buried, "{why}");
    }
    assert_eq!(records(store).await, as_they_were);
    assert!(said(log).await.is_empty());
}

pub async fn of_two_callers_at_once_one_alone_gives_up_on_the_server_and_tells<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    let (srv, team) = (server("srv_1"), ours());
    let words = [word(20, "one"), word(20, "the other")];
    let calls = words.iter().map(|word| store.bury_telling(log, &srv, &team, at(20), word));
    let buried: Vec<bool> = all_at_once(calls.collect()).await.into_iter().map(Result::unwrap).collect();
    assert_eq!(buried.iter().filter(|buried| **buried).count(), 1, "{buried:?}");
    assert_eq!(said(log).await, [if buried[0] { "one" } else { "the other" }]);
}

/// So that the next look finds it still to be given up on, and tells of it.
pub async fn a_server_has_no_record_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: ServerStore + TellsOfServers<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let srv = server("srv_1");
    store.bury_telling(log, &srv, &ours(), at(20), &unwritable(20, "lost")).await.unwrap_err();
    assert_eq!(records(store).await, []);
    assert!(said(log).await.is_empty(), "no half of a word is kept");
    assert!(store.bury_telling(log, &srv, &ours(), at(21), &word(21, "gave up")).await.unwrap());
    assert_eq!(said(log).await, ["gave up"]);
    assert_eq!(records(store).await[0].standing, Standing::Retired);
}
