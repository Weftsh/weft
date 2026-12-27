//! The `StorageStore` contract: `weft_testkit::storage_store_contract!((store, guard))`. A team keeps one bucket
//! connection; connecting again replaces it, and no team reads, replaces or removes another's (decision 0041).

use weft_domain::{BucketPlace, StorageConnection, TeamId, Timestamp};
use weft_ports::StorageStore;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

pub fn connection(of: &str, bucket: &str, prefix: Option<&str>) -> StorageConnection {
    StorageConnection {
        team: team(of),
        place: BucketPlace::parse("https://s3.eu-central-1.amazonaws.com", "eu-central-1", bucket, prefix)
            .unwrap(),
        access_key: format!("AKIA{}", bucket.len()),
        sealed_secret: vec![1, 2, 3, 0, 255],
        connected_at: Timestamp::from_millis(1_000),
    }
}

pub async fn keeps_a_teams_bucket_as_it_was_given(store: &impl StorageStore) {
    assert_eq!(store.connection(&team("team_a")).await.unwrap(), None);
    let kept = connection("team_a", "acme-weft", Some("apps/weft"));
    store.connect(kept.clone()).await.unwrap();
    assert_eq!(store.connection(&team("team_a")).await.unwrap(), Some(kept));
    let root = connection("team_b", "globex", Some(""));
    store.connect(root.clone()).await.unwrap();
    assert_eq!(store.connection(&team("team_b")).await.unwrap(), Some(root));
}

pub async fn connecting_again_replaces_the_teams_bucket(store: &impl StorageStore) {
    store.connect(connection("team_a", "acme-weft", None)).await.unwrap();
    let newer = connection("team_a", "acme-weft-2", None);
    store.connect(newer.clone()).await.unwrap();
    assert_eq!(store.connection(&team("team_a")).await.unwrap(), Some(newer));
}

pub async fn never_reads_or_removes_another_teams_bucket(store: &impl StorageStore) {
    let theirs = connection("team_b", "globex", None);
    store.connect(theirs.clone()).await.unwrap();
    assert_eq!(store.connection(&team("team_a")).await.unwrap(), None);
    assert!(!store.disconnect(&team("team_a")).await.unwrap());
    assert_eq!(store.connection(&team("team_b")).await.unwrap(), Some(theirs));
}

pub async fn disconnecting_forgets_the_bucket_and_says_so(store: &impl StorageStore) {
    store.connect(connection("team_a", "acme-weft", None)).await.unwrap();
    assert!(store.disconnect(&team("team_a")).await.unwrap());
    assert!(!store.disconnect(&team("team_a")).await.unwrap());
    assert_eq!(store.connection(&team("team_a")).await.unwrap(), None);
}

pub async fn names_every_team_that_has_a_bucket(store: &impl StorageStore) {
    assert_eq!(store.connected().await.unwrap(), []);
    for of in ["team_b", "team_a", "team_c"] {
        store.connect(connection(of, "acme-weft", None)).await.unwrap();
    }
    store.disconnect(&team("team_c")).await.unwrap();
    assert_eq!(store.connected().await.unwrap(), [team("team_a"), team("team_b")]);
}

/// The buckets of many teams at once are what each asked team's own read answers, and no other team's.
pub async fn answers_for_each_of_the_teams_asked_for(store: &impl StorageStore) {
    let kept = [("team_c", "globex"), ("team_b", "initech"), ("team_a", "acme-weft")]
        .map(|(of, bucket)| connection(of, bucket, None));
    for one in &kept {
        store.connect(one.clone()).await.unwrap();
    }
    let [c, _, a] = kept;
    let asked = ["team_c", "team_none", "team_a", "team_c"].map(team);
    let expected =
        [(team("team_a"), Ok(Some(a))), (team("team_c"), Ok(Some(c))), (team("team_none"), Ok(None))];
    assert_eq!(store.connections_of(&asked).await.unwrap(), expected.into(), "and nothing of team_b's");
    assert!(store.connections_of(&[]).await.unwrap().is_empty(), "no team asked for is no answer");
}

#[macro_export]
macro_rules! storage_store_contract {
    (async $make:expr, $run:path) => {
        mod storage_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(storage_store; async $make, $run;
                keeps_a_teams_bucket_as_it_was_given, connecting_again_replaces_the_teams_bucket,
                never_reads_or_removes_another_teams_bucket, disconnecting_forgets_the_bucket_and_says_so,
                names_every_team_that_has_a_bucket, answers_for_each_of_the_teams_asked_for);
        }
    };
    ($make:expr) => {
        mod storage_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(storage_store; sync $make;
                keeps_a_teams_bucket_as_it_was_given, connecting_again_replaces_the_teams_bucket,
                never_reads_or_removes_another_teams_bucket, disconnecting_forgets_the_bucket_and_says_so,
                names_every_team_that_has_a_bucket, answers_for_each_of_the_teams_asked_for);
        }
    };
}
