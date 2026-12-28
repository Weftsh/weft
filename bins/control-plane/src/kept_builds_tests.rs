use std::slice::from_ref;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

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
    let says = async || state.kept_builds(&acme).hold(from_ref(&build)).await[0];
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
        assert_eq!(kept.hold(&[build(name)]).await, [InBucket::Unknown]);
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

/// Sixty builds of one project, all in `bucket`, which takes `each` to answer for one: and the most it was asked for at once.
async fn sixty(bucket: &MemoryStore, each: Duration) -> (Vec<KeptObject>, Arc<AtomicUsize>) {
    let project = ProjectId::parse("prj_acme").unwrap();
    let build = |n: usize| KeptObject::Build {
        project: project.clone(),
        revision: RevisionId::parse(&format!("rev_{n}")).unwrap(),
    };
    let builds: Vec<KeptObject> = (0..60).map(build).collect();
    for build in &builds {
        bucket.put(&build.key(), b"a build".to_vec()).await.unwrap();
    }
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let seen = Arc::clone(&most);
    bucket.waits_at_each_get(move || {
        let (now, most) = (Arc::clone(&now), Arc::clone(&most));
        async move {
            most.fetch_max(now.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
            tokio::time::sleep(each).await;
            now.fetch_sub(1, Ordering::Relaxed);
        }
    });
    (builds, seen)
}

/// At 200 ms each they are 12 s one after another, which no number of tries would have made fit in ten.
#[tokio::test(start_paused = true)]
async fn a_server_full_of_builds_is_asked_for_side_by_side_within_a_turns_time() {
    let (state, [bucket]) = plane(["acme"]).await;
    let (builds, most) = sixty(&bucket, Duration::from_millis(200)).await;
    let (acme, began) = (team("acme"), Instant::now());
    let kept = state.kept_builds(&acme);
    assert_eq!(kept.hold(&builds).await, vec![InBucket::Held; 60]);
    assert_eq!((began.elapsed(), most.load(Ordering::Relaxed)), (Duration::from_secs(2), AT_ONCE));
    // As a move is booked it is asked for again, and waits no more.
    assert_eq!(kept.hold(&builds).await, vec![InBucket::Held; 60]);
    assert_eq!(began.elapsed(), Duration::from_secs(2));
}

/// What it said in time stands, and nothing is guessed of the others.
#[tokio::test(start_paused = true)]
async fn what_a_slow_bucket_said_in_time_stands_and_the_others_are_not_known() {
    let (state, [bucket]) = plane(["acme"]).await;
    let (builds, _) = sixty(&bucket, Duration::from_secs(4)).await;
    let (acme, began) = (team("acme"), Instant::now());
    let said = state.kept_builds(&acme).hold(&builds).await;
    assert_eq!(began.elapsed(), A_TURNS_TIME);
    let held = said.iter().filter(|says| **says == InBucket::Held).count();
    let unknown = said.iter().filter(|says| **says == InBucket::Unknown).count();
    assert_eq!((held, unknown), (2 * AT_ONCE, 60 - 2 * AT_ONCE));
}
