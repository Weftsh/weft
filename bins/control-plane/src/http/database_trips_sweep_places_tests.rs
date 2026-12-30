//! How much of the database the uploads' sweep takes (decision 1288): two of ten connections, however many teams have
//! uploads that are to go, and none while a bucket is asked.

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{FakeBuckets, MemoryStore};
use weft_adapter_postgres::Shares;
use weft_domain::{BucketPlace, ProjectId, TeamId, Timestamp, Upload, UploadId, UploadPlace};
use weft_ports::{ObjectStore as _, UploadStore as _};
use weft_testkit::time_that_ran::Limit;

use super::relay::{Relay, new_database, run};
use super::teams::plane_sharing;
use crate::state::{AppState, Postgres};
use crate::upload_sweep::sweep;

/// A few milliseconds: enough for all that may be asked beside something else to be.
const AWAY: Duration = Duration::from_millis(5);

const TEAMS: usize = 32;

/// Two uploads nobody deployed for each of `teams` teams, one in its bucket and one the control plane keeps: the buckets.
pub(super) async fn stale_uploads(
    state: &AppState<Postgres>,
    buckets: &FakeBuckets,
    teams: usize,
) -> Vec<Arc<MemoryStore>> {
    let mut made = Vec::new();
    for t in 0..teams {
        let (team, name) = (TeamId::parse(&format!("team_s{t}")).unwrap(), format!("sweep-{t}"));
        let bucket = buckets.make(&name, "key", "secret");
        let at = BucketPlace::parse("https://s3.example.com", "eu", &name, None).unwrap();
        state.storage(&team).connect(buckets, at, "key", "secret").await.unwrap();
        for place in [UploadPlace::Bucket, UploadPlace::ControlPlane] {
            let upload = Upload {
                id: UploadId::parse(&format!("upl_{t}-{}", place.name())).unwrap(),
                team: team.clone(),
                project: ProjectId::parse("prj_shop").unwrap(),
                bytes: 4,
                sha256: "0".repeat(64),
                place,
                arrived: false,
                deployed: None,
                created_at: Timestamp::from_millis(1),
            };
            assert!(state.uploads.create(&upload).await.unwrap());
            if place == UploadPlace::Bucket {
                bucket.put(&upload.key(), b"tar!".to_vec()).await.unwrap();
            }
        }
        made.push(bucket);
    }
    made
}

/// A control plane that may open `connections` to a database that is `AWAY` and holds what `stale_uploads` made, two hours
/// later.
async fn far(connections: u32) -> (Relay, AppState<Postgres>, Vec<Arc<MemoryStore>>) {
    let url = new_database(&format!("sweep_places_{connections}")).await;
    let buckets = Arc::new(FakeBuckets::default());
    let made = stale_uploads(&plane_sharing(&url, Shares::default()).await, &buckets, TEAMS).await;
    let relay = Relay::slow(&url, AWAY).await;
    let mut state = plane_sharing(&relay.url, Shares::of(connections).unwrap()).await.with_buckets(buckets);
    state.clock = Arc::new(weft_adapter_fakes::ManualClock::at(2 * 60 * 60 * 1_000));
    (relay, state, made)
}

/// The uploads still kept.
async fn left(state: &AppState<Postgres>) -> usize {
    state.uploads.due(Timestamp::from_millis(9), Timestamp::from_millis(9), 50, 500).await.unwrap().len()
}

/// Until 27 December 2026 it had all ten.
#[tokio::test]
async fn a_sweep_holds_two_connections_at_most_however_many_teams_have_uploads_to_go() {
    let (relay, state, buckets) = far(10).await;
    assert_eq!(sweep(&state).await, 2 * TEAMS);
    assert_eq!(relay.most_out(), 2);
    assert_eq!(left(&state).await, 0);
    for bucket in buckets {
        assert_eq!(bucket.list("").await.unwrap(), []);
    }
}

/// Two sweeps share the place, as two of the loops do: whatever either asks without it shows, one upload after another as
/// the control plane's own go too.
#[tokio::test]
async fn a_control_plane_with_five_connections_gives_all_its_sweeps_ask_one() {
    let (relay, state, _buckets) = far(5).await;
    tokio::join!(sweep(&state), sweep(&state));
    assert_eq!(relay.most_out(), 1);
    assert_eq!(left(&state).await, 0);
}

#[tokio::test]
async fn no_connection_is_out_while_every_bucket_is_asked_and_none_has_answered() {
    let (relay, state, buckets) = far(10).await;
    // Connecting it asked each once, to see that the key may.
    let connected: Vec<usize> = buckets.iter().map(|bucket| bucket.deletes_asked()).collect();
    for bucket in &buckets {
        bucket.never_answers_a_delete();
    }
    let sweeping = tokio::spawn({
        let state = state.clone();
        async move { sweep(&state).await }
    });
    let every_bucket = async {
        while buckets.iter().zip(&connected).any(|(bucket, before)| bucket.deletes_asked() == *before) {
            tokio::time::sleep(AWAY).await;
        }
        relay.all_given_back(0).await;
    };
    Limit::of(Duration::from_secs(15))
        .wait_for(every_bucket)
        .await
        .expect("a bucket waits for a place, or a place for a bucket");
    assert!(!sweeping.is_finished());
    sweeping.abort();
    assert_eq!(left(&state).await, TEAMS, "each is kept until its bucket has let go of it");
}

/// Every record's removal fails, and then none.
#[tokio::test]
async fn a_sweep_whose_removals_fail_gives_its_places_back() {
    let (relay, state, _buckets) = far(10).await;
    for statement in [
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''made up''; END'",
        "CREATE TRIGGER refuses BEFORE DELETE ON uploads FOR EACH ROW EXECUTE FUNCTION refuse()",
    ] {
        run(&relay.url, statement).await;
    }
    assert_eq!((sweep(&state).await, left(&state).await), (0, 2 * TEAMS));
    run(&relay.url, "DROP TRIGGER refuses ON uploads").await;
    assert_eq!((sweep(&state).await, left(&state).await), (2 * TEAMS, 0), "found again at the next pass");
    assert_eq!(relay.most_out(), 2);
}
