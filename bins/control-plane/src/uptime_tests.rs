//! Whose checks wait for whose. What a check finds and tells is `http/uptime_tests.rs`.

use std::sync::Mutex;

use weft_adapter_fakes::ManualClock;
use weft_application::NewProject;
use weft_domain::{ProductionAlias, RevisionId, RevisionStatus, TeamId};
use weft_ports::{ActivityStore, DeploymentStore, ProjectStore};
use weft_testkit::deployment_store::revision;
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::fixtures::stop;
use crate::http::tests::state;
use crate::state::InMemory;

/// A project named `quiet…` points at a server that takes the connection and says nothing; the rest answer at once.
#[derive(Debug)]
struct SomeAreSilent {
    began: Instant,
    /// The projects asked about, and how many seconds in.
    asked: Mutex<Vec<(String, u64)>>,
}

impl UptimeProbe for SomeAreSilent {
    async fn check(&self, url: &str) -> weft_domain::Found {
        let name = url.trim_start_matches("https://").split('-').next().unwrap().to_owned();
        let silent = name.starts_with("quiet");
        self.asked.lock().unwrap().push((name, self.began.elapsed().as_secs()));
        if silent {
            tokio::time::sleep(Duration::from_secs(10)).await;
            return weft_domain::Found::Failed { why: "no answer within 10 s".to_owned(), took_ms: 10_000 };
        }
        weft_domain::Found::Answered { status: 200, took_ms: 7 }
    }
}

struct World {
    state: AppState<InMemory>,
    clock: Arc<ManualClock>,
    turns: TeamTurns,
    late: BTreeSet<ProjectId>,
}

impl World {
    /// `quiet` silent productions of `theirs`, made before `shop`, one of `ours`, which answers.
    async fn with(quiet: usize, [theirs, ours]: [&str; 2]) -> Self {
        let mut state = state();
        let clock = Arc::new(ManualClock::at(29_413_440 * 60_000 + 1_000));
        state.clock = clock.clone();
        let named = (0..quiet).map(|n| (theirs, format!("quiet{n:02}")));
        for (team, name) in named.chain([(ours, "shop".to_owned())]) {
            let new = NewProject {
                name,
                repo: "acme/shop".to_owned(),
                root_directory: None,
                production_branch: None,
                dockerfile_path: None,
                node_version: None,
            };
            let project = state.projects().create(&TeamId::parse(team).unwrap(), &new).await.unwrap();
            let ready = revision("rev_1", project.id.as_str(), RevisionStatus::Ready, 0);
            state.deployments.add_revision(ready).await.unwrap();
            let live = Some(RevisionId::parse("rev_1").unwrap());
            let alias = ProductionAlias::from_parts(live, Vec::new(), 1, 1, false);
            state.deployments.save_alias(&project.id, &alias, 0).await.unwrap();
        }
        Self { state, clock, turns: TeamTurns::new(2, 3), late: BTreeSet::new() }
    }

    /// A minute's pass, two of a team's at once and three of all: who was asked, and when into it.
    async fn pass(&mut self) -> Vec<(String, u64)> {
        let probe = Arc::new(SomeAreSilent { began: Instant::now(), asked: Mutex::default() });
        let limit = Limit::of(Duration::from_secs(59));
        for (project, checked) in check_in_turns(&self.state, &probe, &self.turns, &mut self.late).await {
            assert!(matches!(checked, Ok(Some(_))), "{}: {checked:?}", project.name);
        }
        assert!(!limit.is_over(), "it ran into the next minute's");
        self.clock.advance(Duration::from_secs(60));
        std::mem::take(&mut *probe.asked.lock().unwrap())
    }
}

/// Behind one count for every team, the silent team's took every turn there was, ten seconds at a time.
#[tokio::test(start_paused = true)]
async fn a_team_whose_productions_are_silent_waits_for_its_own_and_no_other_team_does() {
    let mut world = World::with(6, ["team_quiet", "team_shop"]).await;
    let asked = world.pass().await;
    assert_eq!(asked.len(), 7);
    assert!(asked.contains(&("shop".to_owned(), 0)), "{asked:?}");
    for second in [0, 10, 20] {
        let together = asked.iter().filter(|(name, at)| name != "shop" && *at == second).count();
        assert_eq!(together, 2, "{asked:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn more_silent_productions_than_a_minute_has_room_for_are_checked_over_two_and_end_no_pass_late() {
    let mut world = World::with(16, ["team_quiet", "team_shop"]).await;
    let first = world.pass().await;
    assert_eq!((first.len(), world.late.len()), (11, 6), "five rounds of two, and shop: {first:?}");
    let second = world.pass().await;
    let mut asked: Vec<String> =
        first.into_iter().chain(second.into_iter().take(7)).map(|(n, _)| n).collect();
    asked.sort();
    asked.dedup();
    assert_eq!(asked.len(), 17, "those left out are first a minute later, and shop with them: {asked:?}");
}

/// Its visitors get a 503, which would be a production that is down.
#[tokio::test(start_paused = true)]
async fn a_stopped_project_is_not_asked_and_never_said_to_be_down_until_it_is_started() {
    let mut world = World::with(1, ["team_quiet", "team_shop"]).await;
    let theirs = TeamId::parse("team_quiet").unwrap();
    let project = world.state.projects().get(&theirs, "quiet00").await.unwrap();
    stop(&world.state, &project).await;
    let said = async |world: &World| {
        let said = world.state.activity.recent(&theirs, 10).await.unwrap();
        said.iter().filter(|entry| entry.what.contains("production is down")).count()
    };
    for _ in 0..4 {
        assert_eq!(world.pass().await, [("shop".to_owned(), 0)]);
    }
    assert_eq!(said(&world).await, 0);
    assert!(world.state.projects.start(&project.id).await.unwrap());
    for _ in 0..4 {
        assert_eq!(world.pass().await.len(), 2, "checked again");
    }
    assert_eq!(said(&world).await, 1);
}
