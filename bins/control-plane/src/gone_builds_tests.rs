use std::sync::Arc;

use tracing::Level;
use weft_adapter_fakes::{FakeBuckets, ManualClock, MemoryStore, RecordingControlPlaneLog};
use weft_application::bucket_clearing::MOST_DEPLOYMENTS;
use weft_domain::{BucketPlace, ObjectKey, Removed, Revision, RevisionId, RevisionStatus, Timestamp};
use weft_ports::{BucketPasses, DeploymentStore, ObjectStore, ProjectStore};
use weft_testkit::deployment_store::revision;

use super::*;
use crate::http::tests::state;
use crate::posthog_logs::send_on;
use crate::state::InMemory;
use crate::telemetry::subscriber;

type State = AppState<InMemory>;

const DAY: u64 = 24 * 60 * 60 * 1000;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// A bucket's name holds no `_`.
fn bucket_of(team: &str) -> String {
    team.replace('_', "-")
}

/// A control plane whose teams have the buckets given back, each named as its team is.
async fn plane<const N: usize>(teams: [&str; N]) -> (State, Arc<ManualClock>, [Arc<MemoryStore>; N]) {
    let buckets = Arc::new(FakeBuckets::default());
    let clock = Arc::new(ManualClock::at(DAY * 100));
    let mut state = state().with_buckets(Arc::clone(&buckets));
    state.clock = clock.clone();
    let made = teams.map(|name| buckets.make(&bucket_of(name), "AKIAACME", "s3cr3t"));
    for name in teams {
        connect(&state, name).await;
    }
    (state, clock, made)
}

async fn connect(state: &State, name: &str) {
    let place =
        BucketPlace::parse("https://s3.eu-central-1.amazonaws.com", "eu-central-1", &bucket_of(name), None)
            .unwrap();
    state.storage(&team(name)).connect(&state.buckets, place, "AKIAACME", "s3cr3t").await.unwrap();
}

/// `of`, a project of `name`'s whose previews `ids` were deployed and then removed.
async fn removed(state: &State, name: &str, of: &str, ids: &[&str]) {
    let project = weft_testkit::project_store::project(of, name, &of.replace('_', "-"));
    state.projects.create(project.clone()).await.unwrap();
    for id in ids {
        let made = revision(id, of, RevisionStatus::Ready, 1);
        state.deployments.add_revision(Revision { branch: "feature".to_owned(), ..made }).await.unwrap();
    }
    let by_ada = Removed { at: Timestamp::from_millis(9), by: "ada".to_owned() };
    state.deployments.remove_branch(&project.id, "feature", None, by_ada).await.unwrap();
}

async fn holds(bucket: &MemoryStore, keys: &[&str]) {
    for key in keys {
        bucket.put(&ObjectKey::parse(key).unwrap(), b"x".to_vec()).await.unwrap();
    }
}

async fn held(bucket: &MemoryStore) -> Vec<String> {
    bucket.list("").await.unwrap().iter().map(ToString::to_string).collect()
}

async fn waiting(state: &State, of: &str) -> usize {
    let of = [ProjectId::parse(of).unwrap()];
    state.deployments.uncleared(&of, Timestamp::from_millis(u64::MAX), 999).await.unwrap().len()
}

/// Beside a removed preview's own, all there may be in a bucket that must stay.
#[tokio::test]
async fn deletes_a_gone_deployments_own_and_nothing_else_of_any_team() {
    let (state, _, [acme, others]) = plane(["acme", "team_other"]).await;
    removed(&state, "acme", "prj_shop", &["rev_1"]).await;
    // Production serves rev_4, a removed one, and can be rolled back to rev_3, another.
    removed(&state, "acme", "prj_blog", &[]).await;
    let blog = ProjectId::parse("prj_blog").unwrap();
    for id in ["rev_3", "rev_4"] {
        state.deployments.add_revision(revision(id, "prj_blog", RevisionStatus::Ready, 1)).await.unwrap();
    }
    let mut alias = state.deployments.alias(&blog).await.unwrap();
    for id in ["rev_3", "rev_4"] {
        alias.promote(&RevisionId::parse(id).unwrap(), RevisionStatus::Ready, alias.version()).unwrap();
    }
    state.deployments.save_alias(&blog, &alias, 0).await.unwrap();
    let by_ada = Removed { at: Timestamp::from_millis(9), by: "ada".to_owned() };
    state.deployments.remove_branch(&blog, "main", None, by_ada).await.unwrap();

    let own =
        ["images/prj_shop/rev_1.tar.gz", "image-cache/prj_shop/rev_1/a.webp", "isr/prj_shop/rev_1/b.html"];
    let stays = [
        "blobs/prj_shop/rev_1/avatar.png",
        "cache/prj_shop/previews.tar.gz",
        "cache/prj_shop/production.tar.gz",
        "image-cache/prj_blog/rev_1/a.webp",
        "images/prj_blog/rev_3.tar.gz",
        "images/prj_blog/rev_4.tar.gz",
        "images/prj_shop/rev_10.tar.gz",
        "isr/prj_blog/rev_4/b.html",
        "isr/prj_shop/rev_10/b.html",
        "uploads/prj_shop/rev_1.tar.gz",
    ];
    holds(&acme, &own).await;
    holds(&acme, &stays).await;
    // A server of another team's, or a person, put things of the same names in its own bucket.
    holds(&others, &own).await;
    look(&state).await;
    assert_eq!(held(&acme).await, stays);
    assert_eq!(held(&others).await.len(), own.len());
    assert_eq!(waiting(&state, "prj_blog").await, 0);
}

/// One team has hundreds of builds to let go of and a bucket that takes each request and never answers.
#[tokio::test]
async fn a_silent_bucket_holds_up_no_other_teams_and_is_tried_again() {
    let (state, _, [silent, ours]) = plane(["acme", "team_other"]).await;
    let ids: Vec<String> = (0..300).map(|n| format!("rev_{n}")).collect();
    removed(&state, "acme", "prj_a", &ids.iter().map(String::as_str).collect::<Vec<_>>()).await;
    removed(&state, "team_other", "prj_g", &["rev_g"]).await;
    holds(&silent, &["images/prj_a/rev_0.tar.gz"]).await;
    holds(&ours, &["images/prj_g/rev_g.tar.gz"]).await;
    silent.never_answers_a_delete();
    let pass = look_within(&state, Duration::from_millis(200));
    tokio::time::timeout(Duration::from_secs(10), pass).await.expect("the pass waits on the silent bucket");
    assert_eq!((held(&silent).await.len(), held(&ours).await.len()), (1, 0));
    assert_eq!(waiting(&state, "prj_a").await, 300, "none is done with");
}

/// One read asks what waits for every team, and gives no more than one team's pass takes.
#[tokio::test]
async fn a_team_with_more_than_a_pass_takes_holds_up_no_other() {
    let (state, _, [many, one]) = plane(["acme", "team_other"]).await;
    let ids: Vec<String> = (0..=MOST_DEPLOYMENTS).map(|n| format!("rev_{n}")).collect();
    let builds: Vec<String> = ids.iter().map(|id| format!("images/prj_a/{id}.tar.gz")).collect();
    removed(&state, "acme", "prj_a", &ids.iter().map(String::as_str).collect::<Vec<_>>()).await;
    removed(&state, "team_other", "prj_g", &["rev_g"]).await;
    holds(&many, &builds.iter().map(String::as_str).collect::<Vec<_>>()).await;
    holds(&one, &["images/prj_g/rev_g.tar.gz"]).await;
    look(&state).await;
    assert_eq!((held(&many).await.len(), held(&one).await.len()), (1, 0));
    look(&state).await;
    assert_eq!(held(&many).await, [""; 0], "the next pass goes on from there");
}

/// What the log says of a pass, warnings and worse.
async fn said(state: &State) -> Vec<String> {
    let (subscriber, _events, switch) = subscriber();
    let kept = switch.on(Level::WARN).unwrap();
    let here = tracing::subscriber::set_default(subscriber);
    look(state).await;
    // The last holds on the lines: `send_on` ends once they are sent.
    drop((here, switch));
    let log = RecordingControlPlaneLog::default();
    send_on(kept, log.clone()).await;
    log.sent().iter().map(|line| line.message().to_owned()).collect()
}

#[tokio::test]
async fn a_read_that_fails_is_said_and_leaves_the_pass_to_the_next() {
    let (state, _, [bucket]) = plane(["acme"]).await;
    removed(&state, "acme", "prj_a", &["rev_1"]).await;
    holds(&bucket, &["images/prj_a/rev_1.tar.gz"]).await;
    let could_not = ["could not look for teams whose buckets hold builds of gone previews"];
    state.storage.fail(true);
    assert_eq!(said(&state).await, could_not);
    state.storage.fail(false);
    state.projects.fail(true);
    assert_eq!(said(&state).await, could_not);
    state.projects.fail(false);
    assert_eq!((held(&bucket).await.len(), waiting(&state, "prj_a").await), (1, 1));
    assert_eq!(said(&state).await, [""; 0]);
    assert_eq!(held(&bucket).await, [""; 0]);
}

/// A team that disconnects its bucket keeps what is in it, and is looked at again once it has one.
#[tokio::test]
async fn a_team_with_no_bucket_is_not_looked_at() {
    let (state, _, [bucket]) = plane(["acme"]).await;
    removed(&state, "acme", "prj_a", &["rev_1"]).await;
    holds(&bucket, &["images/prj_a/rev_1.tar.gz"]).await;
    state.storage(&team("acme")).disconnect().await.unwrap();
    look(&state).await;
    assert_eq!((held(&bucket).await.len(), waiting(&state, "prj_a").await), (1, 1));
    connect(&state, "acme").await;
    look(&state).await;
    assert_eq!(held(&bucket).await, [""; 0]);
}

/// Each control plane makes its passes; what arrives late goes a day after the first of them.
#[tokio::test]
async fn two_control_planes_at_once_make_two_passes_a_day_apart() {
    let (state, clock, [bucket]) = plane(["acme"]).await;
    removed(&state, "acme", "prj_a", &["rev_1", "rev_2"]).await;
    let builds = ["images/prj_a/rev_1.tar.gz", "images/prj_a/rev_2.tar.gz"];
    holds(&bucket, &builds).await;
    tokio::join!(look(&state), look(&state));
    assert_eq!((held(&bucket).await.len(), waiting(&state, "prj_a").await), (0, 2));
    holds(&bucket, &builds).await;
    clock.advance(Duration::from_millis(DAY));
    tokio::join!(look(&state), look(&state));
    assert_eq!((held(&bucket).await.len(), waiting(&state, "prj_a").await), (0, 0));
}
