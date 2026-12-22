//! The `UploadStore` contract: `weft_testkit::upload_store_contract!((store, guard))`.

use weft_domain::upload::{MOST_HELD, MOST_PACKED, SEND_WITHIN};
use weft_domain::{ProjectId, RevisionId, TeamId, Timestamp, Upload, UploadId, UploadPlace};
use weft_ports::UploadStore;

const DIGEST: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
/// 6 December 2026, in milliseconds.
const NOW: u64 = 1_796_582_400_000;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn id(value: &str) -> UploadId {
    UploadId::parse(value).unwrap()
}

fn project(value: &str) -> ProjectId {
    ProjectId::parse(value).unwrap()
}

fn revision(value: &str) -> RevisionId {
    RevisionId::parse(value).unwrap()
}

/// `team_a`'s upload `name` of four bytes for `prj_shop`, made `at`.
fn upload(name: &str, place: UploadPlace, at: u64) -> Upload {
    Upload {
        id: id(name),
        team: team("team_a"),
        project: project("prj_shop"),
        bytes: 4,
        sha256: DIGEST.to_owned(),
        place,
        arrived: false,
        deployed: None,
        created_at: Timestamp::from_millis(at),
    }
}

pub async fn keeps_an_upload_for_its_team_alone(store: &impl UploadStore) {
    let made = upload("upl_1", UploadPlace::Bucket, NOW);
    assert!(store.create(&made).await.unwrap());
    assert_eq!(store.get(&team("team_a"), &id("upl_1")).await.unwrap(), Some(made));
    assert_eq!(store.get(&team("team_b"), &id("upl_1")).await.unwrap(), None, "another team's");
    assert_eq!(store.get(&team("team_a"), &id("upl_2")).await.unwrap(), None);
}

pub async fn holds_the_whole_archive_of_an_upload_it_keeps_once(store: &impl UploadStore) {
    let (a, upl) = (team("team_a"), id("upl_1"));
    store.create(&upload("upl_1", UploadPlace::ControlPlane, NOW)).await.unwrap();
    assert_eq!(store.archive(&a, &upl).await.unwrap(), None, "nothing has arrived");
    assert!(!store.hold(&a, &upl, b"abc".to_vec()).await.unwrap(), "not its size");
    assert!(!store.hold(&team("team_b"), &upl, b"abcd".to_vec()).await.unwrap(), "another team's");
    assert!(store.hold(&a, &upl, b"abcd".to_vec()).await.unwrap());
    assert!(!store.hold(&a, &upl, b"dcba".to_vec()).await.unwrap(), "it has arrived already");
    assert_eq!(store.archive(&a, &upl).await.unwrap(), Some(b"abcd".to_vec()));
    assert_eq!(store.archive(&team("team_b"), &upl).await.unwrap(), None);
    assert!(store.get(&a, &upl).await.unwrap().unwrap().arrived);
}

pub async fn holds_nothing_for_an_upload_kept_in_a_bucket(store: &impl UploadStore) {
    let a = team("team_a");
    store.create(&upload("upl_1", UploadPlace::Bucket, NOW)).await.unwrap();
    assert!(!store.hold(&a, &id("upl_1"), b"abcd".to_vec()).await.unwrap());
    assert_eq!(store.archive(&a, &id("upl_1")).await.unwrap(), None);
    assert!(!store.hold(&a, &id("upl_9"), b"abcd".to_vec()).await.unwrap(), "no such upload");
}

pub async fn deploys_an_upload_once(store: &impl UploadStore) {
    let (a, upl, shop, since) =
        (team("team_a"), id("upl_1"), project("prj_shop"), Timestamp::from_millis(NOW));
    store.create(&upload("upl_1", UploadPlace::Bucket, NOW)).await.unwrap();
    let deployed = store.deploy(&a, &upl, &shop, &revision("rev_1"), since).await.unwrap();
    assert_eq!(deployed.map(|u| u.deployed), Some(Some(revision("rev_1"))));
    assert_eq!(store.deploy(&a, &upl, &shop, &revision("rev_2"), since).await.unwrap(), None, "once");
    let found = store.for_revision(&shop, &revision("rev_1")).await.unwrap();
    assert_eq!(found.map(|u| u.id), Some(upl));
    assert_eq!(store.for_revision(&shop, &revision("rev_2")).await.unwrap(), None);
}

pub async fn deploys_only_a_kept_upload_of_its_project_that_arrived_within_its_window(
    store: &impl UploadStore,
) {
    let (a, shop) = (team("team_a"), project("prj_shop"));
    let rev = revision("rev_1");
    store.create(&upload("upl_1", UploadPlace::ControlPlane, NOW)).await.unwrap();
    let since = Timestamp::from_millis(NOW);
    assert_eq!(store.deploy(&a, &id("upl_1"), &shop, &rev, since).await.unwrap(), None, "not arrived");
    store.hold(&a, &id("upl_1"), b"abcd".to_vec()).await.unwrap();
    let blog = project("prj_blog");
    assert_eq!(store.deploy(&a, &id("upl_1"), &blog, &rev, since).await.unwrap(), None, "another project's");
    assert_eq!(store.deploy(&team("team_b"), &id("upl_1"), &shop, &rev, since).await.unwrap(), None);
    let later = Timestamp::from_millis(NOW + 1);
    assert_eq!(store.deploy(&a, &id("upl_1"), &shop, &rev, later).await.unwrap(), None, "made too long ago");
    assert_eq!(store.deploy(&a, &id("upl_9"), &shop, &rev, since).await.unwrap(), None, "no such upload");
    assert!(store.deploy(&a, &id("upl_1"), &shop, &rev, since).await.unwrap().is_some());
}

pub async fn removes_an_upload_and_what_it_held(store: &impl UploadStore) {
    let (a, upl, shop) = (team("team_a"), id("upl_1"), project("prj_shop"));
    store.create(&upload("upl_1", UploadPlace::ControlPlane, NOW)).await.unwrap();
    store.hold(&a, &upl, b"abcd".to_vec()).await.unwrap();
    store.deploy(&a, &upl, &shop, &revision("rev_1"), Timestamp::from_millis(NOW)).await.unwrap();
    store.remove(&team("team_b"), &upl).await.unwrap();
    assert!(store.get(&a, &upl).await.unwrap().is_some(), "another team cannot remove it");
    store.remove(&a, &upl).await.unwrap();
    assert_eq!(store.get(&a, &upl).await.unwrap(), None);
    assert_eq!(store.archive(&a, &upl).await.unwrap(), None);
    assert_eq!(store.for_revision(&shop, &revision("rev_1")).await.unwrap(), None);
    store.remove(&a, &upl).await.unwrap();
}

pub async fn finds_the_uploads_due_to_go_a_turn_for_each_team(store: &impl UploadStore) {
    for (name, at) in [("upl_3", NOW + 3), ("upl_1", NOW + 1), ("upl_2", NOW + 2), ("upl_4", NOW + 4)] {
        store.create(&upload(name, UploadPlace::Bucket, at)).await.unwrap();
    }
    let other = Upload { team: team("team_b"), ..upload("upl_9", UploadPlace::Bucket, NOW + 3) };
    store.create(&other).await.unwrap();
    // Deployed, and so kept until a day after it was made, its build not over.
    let building = upload("upl_0", UploadPlace::Bucket, NOW);
    store.create(&building).await.unwrap();
    let since = Timestamp::from_millis(0);
    store
        .deploy(&building.team, &building.id, &building.project, &revision("rev_1"), since)
        .await
        .unwrap()
        .unwrap();
    let due = async |undeployed, deployed, each, most| {
        let (undeployed, deployed) = (Timestamp::from_millis(undeployed), Timestamp::from_millis(deployed));
        let found = store.due(undeployed, deployed, each, most).await.unwrap();
        found.into_iter().map(|u| u.id.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(due(NOW + 4, NOW, 10, 10).await, ["upl_1", "upl_9", "upl_2", "upl_3"]);
    assert_eq!(due(NOW + 4, NOW, 10, 2).await, ["upl_1", "upl_9"], "team_a's many leave team_b its turn");
    assert_eq!(due(NOW + 4, NOW, 1, 10).await, ["upl_1", "upl_9"]);
    assert_eq!(due(NOW + 1, NOW + 1, 10, 10).await, ["upl_0"], "a deployed one goes by its own time");
    let ids = |found: Vec<Upload>| found.into_iter().map(|u| u.id.to_string()).collect::<Vec<_>>();
    let all = ["upl_0", "upl_1", "upl_2", "upl_3", "upl_4"];
    assert_eq!(ids(store.list(&team("team_a")).await.unwrap()), all);
    assert_eq!(ids(store.list(&team("team_c")).await.unwrap()), Vec::<String>::new());
}

/// An upload of team_a's that the control plane is to hold, made at `at`.
fn here(name: &str, at: u64) -> Upload {
    upload(name, UploadPlace::ControlPlane, at)
}

/// Fills team_a's share here with `upl_0` and on, none of them sent yet.
async fn fill(store: &impl UploadStore) {
    for n in 0..MOST_HELD {
        assert!(store.create(&here(&format!("upl_{n}"), NOW)).await.unwrap());
    }
    assert!(!store.create(&here("upl_over", NOW)).await.unwrap(), "one over the team's share");
}

/// Up to their number, never another team's or a bucket's, whose bytes are the team's own.
pub async fn keeps_only_so_many_uploads_of_one_team_here(store: &impl UploadStore) {
    fill(store).await;
    assert_eq!(
        store.get(&team("team_a"), &id("upl_over")).await.unwrap(),
        None,
        "refused, it leaves nothing"
    );
    let theirs = Upload { team: team("team_b"), ..here("upl_b", NOW) };
    assert!(store.create(&theirs).await.unwrap(), "another team's share is its own");
    assert!(store.create(&upload("upl_bucket", UploadPlace::Bucket, NOW)).await.unwrap());
    store.remove(&team("team_a"), &id("upl_0")).await.unwrap();
    assert!(store.create(&here("upl_next", NOW)).await.unwrap(), "one that went makes room");
}

/// Once its fifteen minutes are over, an upload never sent holds nothing and never will; one that arrived still does,
/// deployed or not.
pub async fn counts_an_upload_here_while_it_may_still_arrive_and_once_it_has(store: &impl UploadStore) {
    let a = team("team_a");
    fill(store).await;
    assert!(store.hold(&a, &id("upl_1"), b"abcd".to_vec()).await.unwrap());
    let shop = project("prj_shop");
    store.deploy(&a, &id("upl_1"), &shop, &revision("rev_1"), Timestamp::from_millis(NOW)).await.unwrap();
    let later = NOW + u64::try_from(SEND_WITHIN.as_millis()).unwrap();
    for n in 1..MOST_HELD {
        assert!(store.create(&here(&format!("upl_late_{n}"), later)).await.unwrap(), "{n}");
    }
    assert!(!store.create(&here("upl_late_over", later)).await.unwrap());
}

pub async fn keeps_only_so_many_bytes_of_one_teams_uploads_here(store: &impl UploadStore) {
    let large =
        |n: u32| Upload { bytes: MOST_PACKED, ..upload(&format!("upl_{n}"), UploadPlace::ControlPlane, NOW) };
    for n in 0..5 {
        assert!(store.create(&large(n)).await.unwrap());
    }
    assert!(!store.create(&upload("upl_small", UploadPlace::ControlPlane, NOW)).await.unwrap());
    let bucket = Upload { place: UploadPlace::Bucket, ..large(9) };
    assert!(store.create(&bucket).await.unwrap(), "the team's own bucket holds what it likes");
}

#[macro_export]
macro_rules! upload_store_contract {
    (async $make:expr, $run:path) => {
        mod upload_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(upload_store; async $make, $run;
                keeps_an_upload_for_its_team_alone, holds_the_whole_archive_of_an_upload_it_keeps_once,
                holds_nothing_for_an_upload_kept_in_a_bucket, deploys_an_upload_once,
                deploys_only_a_kept_upload_of_its_project_that_arrived_within_its_window,
                removes_an_upload_and_what_it_held, finds_the_uploads_due_to_go_a_turn_for_each_team,
                keeps_only_so_many_uploads_of_one_team_here,
                counts_an_upload_here_while_it_may_still_arrive_and_once_it_has,
                keeps_only_so_many_bytes_of_one_teams_uploads_here);
        }
    };
    ($make:expr) => {
        mod upload_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(upload_store; sync $make;
                keeps_an_upload_for_its_team_alone, holds_the_whole_archive_of_an_upload_it_keeps_once,
                holds_nothing_for_an_upload_kept_in_a_bucket, deploys_an_upload_once,
                deploys_only_a_kept_upload_of_its_project_that_arrived_within_its_window,
                removes_an_upload_and_what_it_held, finds_the_uploads_due_to_go_a_turn_for_each_team,
                keeps_only_so_many_uploads_of_one_team_here,
                counts_an_upload_here_while_it_may_still_arrive_and_once_it_has,
                keeps_only_so_many_bytes_of_one_teams_uploads_here);
        }
    };
}
