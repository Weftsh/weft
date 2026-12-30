//! How much of the database the pass over gone previews' builds takes (decision 1288): of ten connections the two the
//! loops share, however many teams have something to clear, and none while a bucket is asked.

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{FakeBuckets, ManualClock, MemoryStore};
use weft_adapter_postgres::Shares;
use weft_domain::{BucketPlace, ObjectKey, ProjectId, Removed, Revision, RevisionStatus, Timestamp};
use weft_ports::{BucketPasses as _, DeploymentStore as _, ObjectStore as _, ProjectStore as _};
use weft_testkit::{deployment_store::revision, project_store::project, time_that_ran::Limit};

use super::relay::{Relay, new_database};
use super::sweep_places::stale_uploads;
use super::teams::plane_sharing;
use crate::gone_builds::look;
use crate::state::{AppState, Postgres};
use crate::upload_sweep::sweep;

/// A few milliseconds: enough for all that may be asked beside something else to be.
const AWAY: Duration = Duration::from_millis(5);

const TEAMS: usize = 32;

/// Two removed previews of each of `TEAMS` teams, the build of each in its team's bucket: the buckets.
async fn gone_previews(state: &AppState<Postgres>, buckets: &FakeBuckets) -> Vec<Arc<MemoryStore>> {
    let mut made = Vec::new();
    for t in 0..TEAMS {
        let (team, name, of) = (format!("team_g{t}"), format!("gone-{t}"), format!("prj_g{t}"));
        let bucket = buckets.make(&name, "key", "secret");
        let at = BucketPlace::parse("https://s3.example.com", "eu", &name, None).unwrap();
        let project = project(&of, &team, &name);
        state.storage(&project.team).connect(buckets, at, "key", "secret").await.unwrap();
        state.projects.create(project.clone()).await.unwrap();
        for n in 0..2 {
            let id = format!("rev_g{t}-{n}");
            let preview = revision(&id, &of, RevisionStatus::Ready, 1);
            let preview = Revision { branch: "feature".to_owned(), ..preview };
            state.deployments.add_revision(preview).await.unwrap();
            let build = ObjectKey::parse(&format!("images/{of}/{id}.tar.gz")).unwrap();
            bucket.put(&build, b"tar!".to_vec()).await.unwrap();
        }
        let by_ada = Removed { at: Timestamp::from_millis(9), by: "ada".to_owned() };
        state.deployments.remove_branch(&project.id, "feature", None, by_ada).await.unwrap();
        made.push(bucket);
    }
    made
}

/// A control plane that may open ten connections to a database that is `AWAY` and holds what `gone_previews` made and
/// `uploads` teams' uploads that are to go, two hours later.
async fn far(what: &str, uploads: usize) -> (Relay, AppState<Postgres>, Vec<Arc<MemoryStore>>) {
    let url = new_database(&format!("gone_builds_{what}")).await;
    let (before, buckets) = (plane_sharing(&url, Shares::default()).await, Arc::default());
    let made = gone_previews(&before, &buckets).await;
    stale_uploads(&before, &buckets, uploads).await;
    let relay = Relay::slow(&url, AWAY).await;
    let mut state = plane_sharing(&relay.url, Shares::of(10).unwrap()).await.with_buckets(buckets);
    state.clock = Arc::new(ManualClock::at(2 * 60 * 60 * 1_000));
    (relay, state, made)
}

/// The deployments no pass over was noted of yet.
async fn left(state: &AppState<Postgres>) -> usize {
    let every: Vec<ProjectId> = state.projects.all().await.unwrap().into_iter().map(|one| one.id).collect();
    state.deployments.uncleared(&every, Timestamp::from_millis(0), 999).await.unwrap().len()
}

async fn all_cleared(state: &AppState<Postgres>, buckets: &[Arc<MemoryStore>]) {
    assert_eq!(left(state).await, 0);
    for bucket in buckets {
        assert_eq!(bucket.list("").await.unwrap(), []);
    }
}

/// Until 27 December 2026 it had all ten.
#[tokio::test]
async fn a_pass_holds_two_connections_at_most_however_many_teams_have_builds_to_clear() {
    let (relay, state, buckets) = far("places", 0).await;
    assert_eq!(left(&state).await, 2 * TEAMS);
    look(&state).await;
    assert_eq!(relay.most_out(), 2);
    all_cleared(&state, &buckets).await;
}

#[tokio::test]
async fn a_pass_and_the_uploads_sweep_at_once_hold_two_connections_at_most() {
    let (relay, state, buckets) = far("and_sweep", TEAMS).await;
    assert_eq!(tokio::join!(look(&state), sweep(&state)).1, 2 * TEAMS);
    assert_eq!(relay.most_out(), 2);
    all_cleared(&state, &buckets).await;
}

#[tokio::test]
async fn no_connection_is_out_while_every_bucket_is_asked_and_none_has_answered() {
    let (relay, state, buckets) = far("silent", 0).await;
    // Connecting it asked each once, to see that the key may.
    let connected: Vec<usize> = buckets.iter().map(|bucket| bucket.deletes_asked()).collect();
    for bucket in &buckets {
        bucket.never_answers_a_delete();
    }
    let looking = tokio::spawn({
        let state = state.clone();
        async move { look(&state).await }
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
    assert!(!looking.is_finished());
    looking.abort();
    assert_eq!(left(&state).await, 2 * TEAMS, "none is noted until its bucket has let go of it");
}
