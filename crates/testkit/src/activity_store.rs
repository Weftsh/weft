//! The `ActivityStore` contract: `weft_testkit::activity_store_contract!((store, guard))`.

use weft_domain::{Activity, TeamId, Timestamp};
use weft_ports::ActivityStore;

fn ours() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn entry(at: u64, what: &str, done: bool) -> Activity {
    Activity {
        team: ours(),
        at: Timestamp::from_millis(at),
        by: "autoscaler".to_owned(),
        what: what.to_owned(),
        why: format!("because of {what}"),
        done,
    }
}

pub async fn keeps_every_entry_and_gives_the_newest_first(store: &impl ActivityStore) {
    assert!(store.recent(&ours(), 10).await.unwrap().is_empty());
    store.record(entry(1, "added srv_a", true)).await.unwrap();
    store.record(entry(2, "would add a server", false)).await.unwrap();
    store.record(entry(2, "added srv_b", true)).await.unwrap();
    assert_eq!(
        store.recent(&ours(), 10).await.unwrap(),
        [entry(2, "added srv_b", true), entry(2, "would add a server", false), entry(1, "added srv_a", true)]
    );
    assert_eq!(store.recent(&ours(), 1).await.unwrap(), [entry(2, "added srv_b", true)]);
}

pub async fn gives_one_authors_newest_entries_alone(store: &impl ActivityStore) {
    store.record(entry(1, "added srv_a", true)).await.unwrap();
    let mut person = entry(2, "env.set /v1/projects/shop/env/API_URL", true);
    person.by = "octocat".to_owned();
    store.record(person.clone()).await.unwrap();
    assert_eq!(store.recent_by(&ours(), "autoscaler", 10).await.unwrap(), [entry(1, "added srv_a", true)]);
    assert_eq!(store.recent_by(&ours(), "octocat", 10).await.unwrap(), [person]);
    assert!(store.recent_by(&ours(), "nobody", 10).await.unwrap().is_empty());
}

/// However many of what was not done were written since, what was done is still among them, and the other way round.
pub async fn gives_what_was_done_and_what_was_not_each_its_share(store: &impl ActivityStore) {
    store.record(entry(1, "added srv_a", true)).await.unwrap();
    store.record(entry(2, "added srv_b", true)).await.unwrap();
    for at in 3..6 {
        store.record(entry(at, "would add a server", false)).await.unwrap();
    }
    store.record(entry(6, "added srv_c", true)).await.unwrap();
    let theirs = TeamId::parse("team_b").unwrap();
    store.record(Activity { team: theirs, ..entry(7, "added srv_d", true) }).await.unwrap();
    assert_eq!(
        store.recent_done_and_not(&ours(), 2).await.unwrap(),
        [
            entry(6, "added srv_c", true),
            entry(5, "would add a server", false),
            entry(4, "would add a server", false),
            entry(2, "added srv_b", true)
        ]
    );
}

/// Each team reads its own log: another team's entries, the autoscaler's included, are never in it.
pub async fn keeps_each_teams_log_apart(store: &impl ActivityStore) {
    let theirs = TeamId::parse("team_b").unwrap();
    store.record(entry(1, "added srv_a", true)).await.unwrap();
    store.record(Activity { team: theirs.clone(), ..entry(2, "added srv_b", true) }).await.unwrap();
    assert_eq!(store.recent(&ours(), 10).await.unwrap(), [entry(1, "added srv_a", true)]);
    assert_eq!(store.recent_by(&ours(), "autoscaler", 10).await.unwrap(), [entry(1, "added srv_a", true)]);
    let their_log = store.recent(&theirs, 10).await.unwrap();
    assert_eq!(their_log.iter().map(|e| e.what.as_str()).collect::<Vec<_>>(), ["added srv_b"]);
}

/// What a server said of itself is in the log's words.
pub async fn takes_text_whatever_a_program_put_in_it(store: &impl ActivityStore) {
    store.record(entry(1, crate::HOSTILE, true)).await.unwrap();
    assert_eq!(store.recent(&ours(), 10).await.unwrap(), [entry(1, crate::HOSTILE_KEPT, true)]);
}

#[macro_export]
macro_rules! activity_store_contract {
    (async $make:expr, $run:path) => {
        mod activity_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(activity_store; async $make, $run;
                takes_text_whatever_a_program_put_in_it, keeps_every_entry_and_gives_the_newest_first,
                gives_one_authors_newest_entries_alone,
                gives_what_was_done_and_what_was_not_each_its_share,
                keeps_each_teams_log_apart);
        }
    };
    ($make:expr) => {
        mod activity_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(activity_store; sync $make;
                takes_text_whatever_a_program_put_in_it, keeps_every_entry_and_gives_the_newest_first,
                gives_one_authors_newest_entries_alone,
                gives_what_was_done_and_what_was_not_each_its_share,
                keeps_each_teams_log_apart);
        }
    };
}
