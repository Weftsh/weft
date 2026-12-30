use std::sync::Arc;

use tokio::time::Instant;
use tracing::Level;
use weft_adapter_fakes::{FakeBuckets, HeldOnTo, ManualClock, MemoryStore, RecordingControlPlaneLog};
use weft_application::bucket_clearing::MOST_DEPLOYMENTS;
use weft_domain::{BucketPlace, ObjectKey, Removed, Revision, RevisionId, RevisionStatus, Timestamp};
use weft_ports::{BucketPasses, DeploymentStore, ObjectStore, ProjectStore};
use weft_testkit::deployment_store::revision;
use weft_testkit::time_that_ran::Limit;
use weft_testkit::traced::traced_through;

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
    Limit::of(Duration::from_secs(10)).wait_for(pass).await.expect("the pass waits on the silent bucket");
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
    let here = weft_testkit::heard_while_kept(subscriber);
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

/// One team with a bucket and the builds of `prj_a`'s removed previews `ids` in it.
async fn acme_with(ids: &[&str]) -> (State, Arc<MemoryStore>) {
    let (state, _, [bucket]) = plane(["acme"]).await;
    removed(&state, "acme", "prj_a", ids).await;
    for id in ids {
        holds(&bucket, &[build(id).as_str()]).await;
    }
    (state, bucket)
}

fn build(id: &str) -> ObjectKey {
    ObjectKey::parse(&format!("images/prj_a/{id}.tar.gz")).unwrap()
}

/// Why a pass said that a team's builds are left.
async fn left_for(state: &State) -> Vec<String> {
    let ((), said) = traced_through(look(state)).await;
    said.iter().filter_map(|event| event.fields.get("error").cloned()).collect()
}

/// The deployments of `prj_a` no pass over was noted of yet.
async fn not_noted(state: &State) -> Vec<String> {
    let of = [ProjectId::parse("prj_a").unwrap()];
    let left = state.deployments.uncleared(&of, Timestamp::from_millis(0), 999).await.unwrap();
    left.iter().map(|one| one.revision.to_string()).collect()
}

/// `specs/tla/PreviewRemoval.tla`: `SweepNotes` comes only after `SweepClears`, and a day later each is looked at again
/// (`PreviewRemovalBucketMC.must-fail-once.cfg`).
#[tokio::test]
async fn of_two_deployments_the_one_its_bucket_holds_on_to_is_not_noted() {
    let (state, bucket) = acme_with(&["rev_1", "rev_2"]).await;
    bucket.holds_on_to(&build("rev_1"), HeldOnTo::Refused);
    assert_eq!(left_for(&state).await.len(), 1);
    assert_eq!(bucket.list("").await.unwrap(), [build("rev_1")]);
    assert_eq!(not_noted(&state).await, ["rev_1"]);
    assert_eq!(waiting(&state, "prj_a").await, 2, "the other has its last pass to come");
}

#[tokio::test(start_paused = true)]
async fn what_went_before_its_bucket_fell_silent_is_noted_in_the_same_pass() {
    let (state, bucket) = acme_with(&["rev_1", "rev_2", "rev_3"]).await;
    bucket.holds_on_to(&build("rev_2"), HeldOnTo::Silent);
    let (began, asked) = (Instant::now(), bucket.deletes_asked());
    let said = left_for(&state).await;
    assert!(matches!(said.as_slice(), [one] if one.ends_with("took longer than 60 s")), "{said:?}");
    assert_eq!(not_noted(&state).await, ["rev_2", "rev_3"]);
    assert_eq!(began.elapsed().as_secs(), A_TEAMS_TIME.as_secs());
    assert_eq!(bucket.deletes_asked() - asked, 2, "asked nothing once its time was up");
}

/// Others hold every place for three minutes at a time, so each thing the pass asks the database waits three times as
/// long as a bucket may take.
#[tokio::test(start_paused = true)]
async fn a_wait_for_the_database_is_not_called_a_slow_bucket() {
    let (state, bucket) = acme_with(&["rev_1", "rev_2"]).await;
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
    assert_eq!(left_for(&state).await, [""; 0]);
    // Three reads for every team, two for this one, and a note of each deployment.
    assert!(began.elapsed() >= 21 * A_TEAMS_TIME, "{:?}: it waited for no place", began.elapsed());
    assert_eq!((not_noted(&state).await, bucket.list("").await.unwrap()), (Vec::new(), Vec::new()));
    others.iter().for_each(tokio::task::JoinHandle::abort);
}
