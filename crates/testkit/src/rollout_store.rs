//! The `RolloutStore` contract: `weft_testkit::rollout_store_contract!((store, guard))`. The one agent rollout
//! is saved whole, by compare-and-set on its revision, so a save from a stale read changes nothing
//! (`specs/tla/AgentUpdate.tla`, decision 0069).

use std::collections::BTreeMap;

use weft_domain::{Health, Rollout, ServerId, Stage, Taken, TeamId};
use weft_ports::RolloutStore;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn taken(of: &str, previous: &str, at: u64, health: Option<Health>, detail: Option<&str>) -> Taken {
    let healthy_at = (health == Some(Health::Healthy)).then_some(at + 30);
    let (previous, detail) = (previous.to_owned(), detail.map(str::to_owned));
    Taken { team: team(of), previous, at, health, healthy_at, detail }
}

/// A rollout part way through: early, halted by a server that went back, with one server of each kind, of two teams.
fn halted_at_early() -> Rollout {
    let went_back = "srv_b did not run 1.4.0: it did not start";
    let servers = BTreeMap::from([
        (server("srv_a"), taken("team_a", "1.3.0", 1_000, Some(Health::Healthy), None)),
        (server("srv_b"), taken("team_a", "1.2.9", 2_000, Some(Health::Unhealthy), Some(went_back))),
        (server("srv_c"), taken("team_b", "1.3.0", 3_000, None, None)),
    ]);
    let mut rollout =
        Rollout::from_parts("1.4.0".into(), Stage::Early, true, Some(went_back.into()), 500, None, servers);
    rollout.stage_at = Some(1_900);
    rollout
}

pub async fn keeps_nothing_until_a_rollout_is_saved(store: &impl RolloutStore) {
    assert_eq!(store.current().await.unwrap(), None);
    let rollout = Rollout::new("1.4.0", 500);
    assert_eq!(store.save(&rollout, Some(1)).await.unwrap(), None, "there is no revision 1 to save over");
    assert_eq!(store.current().await.unwrap(), None);
}

pub async fn saves_a_rollout_whole_and_reads_it_back(store: &impl RolloutStore) {
    let rollout = halted_at_early();
    let revision = store.save(&rollout, None).await.unwrap().expect("the first save is kept");
    assert_eq!(store.current().await.unwrap(), Some((rollout, revision)));
}

pub async fn keeps_when_a_rollout_finished_until_another_starts(store: &impl RolloutStore) {
    let servers = BTreeMap::from([
        (server("srv_a"), taken("team_a", "1.3.0", 1_000, Some(Health::Healthy), None)),
        (server("srv_b"), taken("team_b", "1.3.0", 9_000, None, None)),
    ]);
    let finished = Rollout::from_parts("1.4.0".into(), Stage::All, false, None, 500, Some(9_000), servers);
    let revision = store.save(&finished, None).await.unwrap().unwrap();
    assert_eq!(store.current().await.unwrap(), Some((finished, revision)));
    let next = Rollout::new("1.4.1", 10_000);
    let after = store.save(&next, Some(revision)).await.unwrap().unwrap();
    assert_eq!(store.current().await.unwrap(), Some((next, after)), "a new one has not");
}

/// A server's first call on the release comes after it took it, so it is written over a row that is there.
pub async fn keeps_when_a_server_first_called_in_on_the_release(store: &impl RolloutStore) {
    let mut rollout = Rollout::new("1.4.0", 500);
    let srv = server("srv_a");
    rollout.took((&srv, &team("team_a")), "1.3.0", 600);
    let revision = store.save(&rollout, None).await.unwrap().unwrap();
    rollout.heard(&srv, "1.4.0", None, 700);
    store.save(&rollout, Some(revision)).await.unwrap().unwrap();
    let (kept, _) = store.current().await.unwrap().unwrap();
    assert_eq!(kept.taken()[&srv].healthy_at, Some(700));
    assert_eq!(kept, rollout);
    // Kept for one that says later that its apps are silent: it tells it from one that never called in.
    rollout.silent(&srv, "1.4.0", ("1.4.0", 1), 800);
    let (_, revision) = store.current().await.unwrap().unwrap();
    store.save(&rollout, Some(revision)).await.unwrap().unwrap();
    let (kept, _) = store.current().await.unwrap().unwrap();
    assert_eq!(
        (kept.taken()[&srv].health, kept.taken()[&srv].healthy_at),
        (Some(Health::Unhealthy), Some(700))
    );
}

pub async fn refuses_a_save_from_a_stale_read(store: &impl RolloutStore) {
    let first = Rollout::new("1.4.0", 500);
    let read = store.save(&first, None).await.unwrap().unwrap();
    assert_eq!(store.save(&first, None).await.unwrap(), None, "one was saved already");
    let mut took = first.clone();
    took.took((&server("srv_a"), &team("team_a")), "1.3.0", 600);
    let after = store.save(&took, Some(read)).await.unwrap().expect("saved over what it read");
    assert_ne!(after, read, "every save moves the revision on");
    let mut halted = first.clone();
    halted.kill();
    assert_eq!(store.save(&halted, Some(read)).await.unwrap(), None, "read before the other save");
    assert_eq!(store.current().await.unwrap(), Some((took, after)));
}

pub async fn keeps_only_the_servers_the_saved_rollout_holds(store: &impl RolloutStore) {
    let read = store.save(&halted_at_early(), None).await.unwrap().unwrap();
    let mut next = Rollout::new("1.4.1", 9_000);
    next.took((&server("srv_d"), &team("team_a")), "1.4.0", 9_100);
    let after = store.save(&next, Some(read)).await.unwrap().unwrap();
    let (kept, revision) = store.current().await.unwrap().unwrap();
    assert_eq!(revision, after);
    assert_eq!(kept.taken().keys().map(ServerId::as_str).collect::<Vec<_>>(), ["srv_d"]);
    assert_eq!(kept, next);
}

pub async fn keeps_one_of_two_saves_from_the_same_read(store: &impl RolloutStore) {
    let read = store.save(&Rollout::new("1.4.0", 500), None).await.unwrap().unwrap();
    let saves: Vec<Rollout> = (0..8)
        .map(|n| {
            let mut rollout = Rollout::new("1.4.0", 500);
            rollout.took((&server(&format!("srv_{n}")), &team("team_a")), "1.3.0", 600);
            rollout
        })
        .collect();
    let answers = crate::all_at_once(saves.iter().map(|r| store.save(r, Some(read))).collect()).await;
    let kept: Vec<usize> =
        answers.iter().enumerate().filter(|(_, a)| matches!(a, Ok(Some(_)))).map(|(n, _)| n).collect();
    assert_eq!(kept.len(), 1, "exactly one save from the same read is kept: {answers:?}");
    let (current, _) = store.current().await.unwrap().unwrap();
    assert_eq!(current, saves[kept[0]]);
}

/// Each save takes the place of a rollout and of the server it holds: a read beside it finds the two of one save.
pub async fn reads_a_rollout_and_its_servers_of_one_moment(store: &impl RolloutStore) {
    let of = |n: u64| {
        let mut rollout = Rollout::new(format!("1.4.{n}"), 500 + n);
        rollout.took((&server(&format!("srv_{n}")), &team("team_a")), "1.3.0", 600 + n);
        rollout
    };
    let mut revision = store.save(&of(0), None).await.unwrap().unwrap();
    for n in 1..=50 {
        let next = of(n);
        let save = async {
            revision = store.save(&next, Some(revision)).await.unwrap().unwrap();
            Vec::new()
        };
        let read = async {
            let mut read = Vec::new();
            for _ in 0..4 {
                read.push(store.current().await.unwrap().unwrap().0);
            }
            read
        };
        let both: Vec<std::pin::Pin<Box<dyn Future<Output = Vec<Rollout>> + '_>>> =
            vec![Box::pin(read), Box::pin(save)];
        for found in crate::all_at_once(both).await.into_iter().flatten() {
            assert!([of(n - 1), of(n)].contains(&found), "of two saves: {found:?}");
        }
    }
}

/// A server's word of why it could not run the release, and the rollout it halts.
pub async fn takes_text_whatever_a_program_put_in_it(store: &impl RolloutStore) {
    let mut rollout = Rollout::new("1.4.0", 500);
    let (srv, of) = (server("srv_a"), team("team_a"));
    rollout.took((&srv, &of), "1.3.0", 600);
    rollout.heard(&srv, "1.3.0", Some(("1.4.0", crate::HOSTILE)), 700);
    store.save(&rollout, None).await.unwrap();
    let (kept, _) = store.current().await.unwrap().unwrap();
    let why = format!("did not run 1.4.0: {}", crate::HOSTILE_KEPT);
    assert_eq!(kept.taken()[&srv].detail.as_deref(), Some(why.as_str()));
}

#[macro_export]
macro_rules! rollout_store_contract {
    (async $make:expr, $run:path) => {
        mod rollout_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(rollout_store; async $make, $run;
                keeps_nothing_until_a_rollout_is_saved, saves_a_rollout_whole_and_reads_it_back,
                takes_text_whatever_a_program_put_in_it, keeps_when_a_rollout_finished_until_another_starts,
                keeps_when_a_server_first_called_in_on_the_release, refuses_a_save_from_a_stale_read,
                keeps_only_the_servers_the_saved_rollout_holds,
                keeps_one_of_two_saves_from_the_same_read, reads_a_rollout_and_its_servers_of_one_moment);
        }
    };
    ($make:expr) => {
        mod rollout_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(rollout_store; sync $make;
                keeps_nothing_until_a_rollout_is_saved, saves_a_rollout_whole_and_reads_it_back,
                takes_text_whatever_a_program_put_in_it, keeps_when_a_rollout_finished_until_another_starts,
                keeps_when_a_server_first_called_in_on_the_release, refuses_a_save_from_a_stale_read,
                keeps_only_the_servers_the_saved_rollout_holds,
                keeps_one_of_two_saves_from_the_same_read, reads_a_rollout_and_its_servers_of_one_moment);
        }
    };
}
