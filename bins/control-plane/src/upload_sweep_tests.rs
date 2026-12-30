use std::sync::Arc;

use tokio::time::Instant;
use weft_adapter_fakes::{FakeBuckets, HeldOnTo, ManualClock, MemoryStore};
use weft_domain::{BucketPlace, ProjectId, Timestamp, UploadId};
use weft_ports::{Clock, ObjectStore, UploadStore};
use weft_testkit::time_that_ran::Limit;
use weft_testkit::traced::traced_through;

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
        Limit::of(Duration::from_secs(10)).wait_for(sweep_within(&state, Duration::from_millis(200))).await;
    assert_eq!(swept.expect("the pass waits on the silent bucket"), 2);
    assert_eq!((left(&state, &acme).await, left(&state, &globex).await), (600, 0));
    assert_eq!(ours.list("").await.unwrap(), []);
}

/// A control plane two hours after the folders were sent, and `team_acme`'s bucket with `count` of them.
async fn acme_with(count: usize) -> (State, TeamId, Arc<MemoryStore>) {
    let buckets = Arc::new(FakeBuckets::default());
    let mut state = state().with_buckets(Arc::clone(&buckets));
    state.clock = Arc::new(ManualClock::at(2 * 60 * 60 * 1_000));
    let acme = team("acme");
    let bucket = with_uploads(&state, &buckets, &acme, count).await;
    (state, acme, bucket)
}

/// What a pass came to, and why it said that uploads are left.
async fn swept(state: &State, each: Duration) -> (usize, Vec<String>) {
    let (went, said) = traced_through(sweep_within(state, each)).await;
    (went, said.iter().filter_map(|event| event.fields.get("error").cloned()).collect())
}

async fn ids(state: &State, team: &TeamId) -> Vec<String> {
    state.uploads.list(team).await.unwrap().iter().map(|upload| upload.id.to_string()).collect()
}

/// `specs/tla/FolderUpload.tla`: the archive goes first and its record after it
/// (`FolderUploadMC.must-fail-unordered.cfg`), so what the bucket holds on to is found again.
#[tokio::test]
async fn an_upload_its_bucket_holds_on_to_keeps_its_record_and_no_other_does() {
    let (state, acme, bucket) = acme_with(3).await;
    let held = state.uploads.list(&acme).await.unwrap().remove(1);
    bucket.holds_on_to(&held.key(), HeldOnTo::Refused);
    let (went, said) = swept(&state, A_TEAMS_TIME).await;
    assert_eq!((went, ids(&state, &acme).await), (2, vec![held.id.to_string()]));
    assert_eq!(bucket.list("").await.unwrap(), [held.key()]);
    assert!(matches!(said.as_slice(), [one] if one.starts_with(held.id.as_str())), "{said:?}");
}

#[tokio::test(start_paused = true)]
async fn what_went_before_its_bucket_fell_silent_is_forgotten_in_the_same_pass() {
    let (state, acme, bucket) = acme_with(3).await;
    let last = state.uploads.list(&acme).await.unwrap().remove(2);
    bucket.holds_on_to(&last.key(), HeldOnTo::Silent);
    let began = Instant::now();
    let slow = "its bucket took longer than 20 s".to_owned();
    assert_eq!(swept(&state, A_TEAMS_TIME).await, (2, vec![slow]));
    assert_eq!(ids(&state, &acme).await, [last.id.to_string()]);
    assert_eq!(began.elapsed().as_secs(), A_TEAMS_TIME.as_secs());
}

/// Others hold every place for a minute at a time, so each thing the sweep asks the database waits three times as long as
/// a bucket may take.
#[tokio::test(start_paused = true)]
async fn a_wait_for_the_database_is_not_called_a_slow_bucket() {
    let (state, acme, bucket) = acme_with(2).await;
    let places = state.database.loop_places.clone();
    let others = (0..places.most()).map(|_| {
        let places = places.clone();
        tokio::spawn(async move {
            loop {
                places.ask(tokio::time::sleep(3 * A_TEAMS_TIME)).await;
            }
        })
    });
    let others: Vec<_> = others.collect();
    tokio::task::yield_now().await;
    let began = Instant::now();
    assert_eq!(swept(&state, A_TEAMS_TIME).await, (2, Vec::new()));
    assert!(began.elapsed() >= 9 * A_TEAMS_TIME, "{:?}: it waited for no place", began.elapsed());
    assert_eq!((left(&state, &acme).await, bucket.list("").await.unwrap()), (0, Vec::new()));
    others.iter().for_each(tokio::task::JoinHandle::abort);
}

/// A clock that panics as it is read, which the sweep does in a place.
struct Broken;

impl Clock for Broken {
    fn now(&self) -> Timestamp {
        panic!("made up")
    }
}

#[tokio::test]
async fn a_pass_that_fails_or_panics_gives_its_place_back() {
    let (mut state, acme, _bucket) = acme_with(2).await;
    let places = state.database.loop_places.clone();
    state.storage.fail(true);
    assert_eq!(swept(&state, A_TEAMS_TIME).await.0, 0);
    assert_eq!(places.free(), places.most());
    state.storage.fail(false);
    let clock = std::mem::replace(&mut state.clock, Arc::new(Broken));
    let broken = state.clone();
    assert!(tokio::spawn(async move { sweep(&broken).await }).await.unwrap_err().is_panic());
    assert_eq!(places.free(), places.most());
    state.clock = clock;
    assert_eq!((sweep(&state).await, left(&state, &acme).await), (2, 0));
}
