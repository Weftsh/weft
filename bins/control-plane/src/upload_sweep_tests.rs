use std::sync::Arc;

use weft_adapter_fakes::{FakeBuckets, ManualClock, MemoryStore};
use weft_domain::{BucketPlace, ProjectId, Timestamp, UploadId};
use weft_ports::{ObjectStore, UploadStore};

use super::*;
use crate::http::tests::state;
use crate::state::InMemory;

type State = AppState<InMemory>;

/// `team`'s own bucket, with `count` folders in it nobody deployed.
async fn with_uploads(state: &State, buckets: &FakeBuckets, team: &TeamId, count: usize) -> Arc<MemoryStore> {
    let bucket = buckets.make(team.as_str(), "AKIAACME", "s3cr3t");
    let place =
        BucketPlace::parse("https://s3.eu-central-1.amazonaws.com", "eu-central-1", team.as_str(), None)
            .unwrap();
    state.storage(team).connect(&state.buckets, place, "AKIAACME", "s3cr3t").await.unwrap();
    for n in 0..count {
        let upload = Upload {
            id: UploadId::parse(&format!("upl_{team}-{n}")).unwrap(),
            team: team.clone(),
            project: ProjectId::parse("prj_shop").unwrap(),
            bytes: 4,
            sha256: "0".repeat(64),
            place: UploadPlace::Bucket,
            arrived: false,
            deployed: None,
            created_at: Timestamp::from_millis(1),
        };
        state.uploads.create(&upload).await.unwrap();
        bucket.put(&upload.key(), b"tar!".to_vec()).await.unwrap();
    }
    bucket
}

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

async fn left(state: &State, team: &TeamId) -> usize {
    state.uploads.list(team).await.unwrap().len()
}

/// One team has thousands of folders due and a bucket that takes each request and never answers: another team's one
/// folders go in the same pass, which ends once the silent bucket has had its time.
#[tokio::test]
async fn a_team_with_many_stale_uploads_and_a_silent_bucket_holds_up_no_other_teams() {
    let buckets = Arc::new(FakeBuckets::default());
    let mut state = state().with_buckets(Arc::clone(&buckets));
    state.clock = Arc::new(ManualClock::at(2 * 60 * 60 * 1_000));
    let (acme, globex) = (team("acme"), team("globex"));
    let silent = with_uploads(&state, &buckets, &acme, 600).await;
    silent.never_answers_a_delete();
    let ours = with_uploads(&state, &buckets, &globex, 2).await;
    let swept =
        tokio::time::timeout(Duration::from_secs(10), sweep_within(&state, Duration::from_millis(200)));
    assert_eq!(swept.await.expect("the pass waits on the silent bucket"), 2);
    assert_eq!((left(&state, &acme).await, left(&state, &globex).await), (600, 0));
    assert_eq!(ours.list("").await.unwrap(), []);
}
