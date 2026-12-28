use std::sync::Arc;

use tokio::time::Instant;
use weft_adapter_fakes::{FakeBuckets, MemoryStore};
use weft_domain::{
    AgentReport, EnvTarget, Placement, ProjectId, Revision, RevisionId, RevisionStatus, ServerId, Standing,
};
use weft_ports::{Clock, DeploymentStore, MoveStore, ProjectStore, ServerStore, StoreOperation};
use weft_testkit::deployment_store::revision;

use super::*;
use crate::fixtures::bucket_of;
use crate::moving::step_every_team;
use crate::state::InMemory;

type State = AppState<InMemory>;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

/// A control plane whose teams have the buckets given back, each named as its team is.
async fn plane<const N: usize>(teams: [&str; N]) -> (State, [Arc<MemoryStore>; N]) {
    let buckets = Arc::new(FakeBuckets::default());
    let state = crate::http::tests::state().with_buckets(Arc::clone(&buckets));
    let mut made = Vec::new();
    for name in teams {
        made.push(bucket_of(&state, &buckets, &team(name)).await);
    }
    (state, made.try_into().unwrap())
}

/// The only build of `name`'s app.
fn build(name: &str) -> KeptObject {
    let (project, revision) = (format!("prj_{name}"), format!("rev_{name}"));
    KeptObject::Build {
        project: ProjectId::parse(&project).unwrap(),
        revision: RevisionId::parse(&revision).unwrap(),
    }
}

/// `name`, a team whose one app, deployed from a folder or a commit, runs on a server that a person drains, beside another.
async fn drains(state: &State, name: &str, commit: Option<&str>) {
    let (project, now) = (format!("prj_{name}"), state.clock.now());
    let made = weft_testkit::project_store::project(&project, name, name);
    state.projects.create(made.clone()).await.unwrap();
    let deployed = revision(&format!("rev_{name}"), &project, RevisionStatus::Ready, 1);
    let deployed = Revision { commit: commit.map(str::to_owned), ..deployed };
    state.deployments.add_revision(deployed.clone()).await.unwrap();
    let mut alias = state.deployments.alias(&made.id).await.unwrap();
    alias.promote(&deployed.id, RevisionStatus::Ready, alias.version()).unwrap();
    state.deployments.save_alias(&made.id, &alias, 0).await.unwrap();
    for id in [leaves(name), format!("srv_{name}_other")] {
        let report = AgentReport::new("0.3.0", Some(4_096));
        state.servers.seen(&ServerId::parse(&id).unwrap(), &made.team, &report, now).await.unwrap();
    }
    let server = ServerId::parse(&leaves(name)).unwrap();
    let environment = EnvTarget::Production;
    let app =
        Placement { project: made.id, environment, server: server.clone(), memory_mb: 512, placed_at: now };
    state.servers.place(app).await.unwrap().unwrap();
    assert!(state.servers.stand(&server, Standing::Active, Standing::Draining, false).await.unwrap());
}

fn leaves(name: &str) -> String {
    format!("srv_{name}")
}

#[tokio::test]
async fn says_what_the_bucket_holds_and_never_guesses() {
    let (state, [bucket]) = plane(["acme"]).await;
    let (acme, build) = (team("acme"), build("acme"));
    let says = async || state.kept_builds(&acme).holds(&build).await;
    assert_eq!(says().await, InBucket::NotYet);
    // One of another revision whose id begins the same.
    let another = KeptObject::Build {
        project: build.project().clone(),
        revision: RevisionId::parse("rev_acme2").unwrap(),
    };
    bucket.put(&another.key(), b"a build".to_vec()).await.unwrap();
    assert_eq!(says().await, InBucket::NotYet);
    for bytes in [&b""[..], b"a build"] {
        bucket.put(&build.key(), bytes.to_vec()).await.unwrap();
        assert_eq!(says().await, InBucket::Held, "{} bytes", bytes.len());
    }
    bucket.deny(StoreOperation::Get);
    assert_eq!(says().await, InBucket::Unknown);
    bucket.allow(StoreOperation::Get);
    state.storage.fail(true);
    assert_eq!(says().await, InBucket::Unknown, "whether there is one cannot be read");
    state.storage.fail(false);
    state.storage(&acme).disconnect().await.unwrap();
    assert_eq!(says().await, InBucket::NoBucket);
}

/// Ten seconds in all, however many builds hang on it: every other team's moves wait behind this one's.
#[tokio::test(start_paused = true)]
async fn a_bucket_that_never_answers_is_waited_on_for_ten_seconds_in_all() {
    let (state, [silent]) = plane(["acme"]).await;
    silent.never_answers_a_get();
    let acme = team("acme");
    let (kept, began) = (state.kept_builds(&acme), Instant::now());
    for name in ["one", "two", "three"] {
        assert_eq!(kept.holds(&build(name)).await, InBucket::Unknown);
    }
    assert_eq!(began.elapsed().as_secs(), 10);
}

#[tokio::test(start_paused = true)]
async fn a_team_whose_bucket_never_answers_waits_and_the_others_take_their_turns() {
    let (state, [silent, answers]) = plane(["acme", "globex"]).await;
    silent.never_answers_a_get();
    answers.put(&build("globex").key(), b"a build".to_vec()).await.unwrap();
    for name in ["acme", "globex"] {
        drains(&state, name, None).await;
    }
    assert_eq!(step_every_team(&state).await, [(team("acme"), Ok(false)), (team("globex"), Ok(true))]);
    let moving = state.servers.moving().await.unwrap();
    let moving: Vec<&str> = moving.iter().map(|m| m.team.as_str()).collect();
    assert_eq!(moving, ["globex"]);
    let stands = state.servers.list(&team("acme")).await.unwrap();
    let stands = stands.iter().find(|server| server.id.as_str() == leaves("acme")).unwrap().standing;
    assert_eq!(stands, Standing::Draining, "it waits, and asks again");
}

/// Neither is its connection read, nor its secret opened.
#[tokio::test(start_paused = true)]
async fn a_turn_in_which_no_app_from_a_folder_would_move_asks_no_bucket() {
    let (state, [silent]) = plane(["acme"]).await;
    silent.never_answers_a_get();
    drains(&state, "acme", Some("c0ffee")).await;
    state.storage.fail(true);
    let began = Instant::now();
    assert_eq!(step_every_team(&state).await, [(team("acme"), Ok(true))]);
    assert_eq!(began.elapsed(), Duration::ZERO);
}
