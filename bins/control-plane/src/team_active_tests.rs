use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use weft_adapter_fakes::{ManualClock, RecordingAnalytics};
use weft_application::NewProject;
use weft_domain::{AgentReport, Captured, ProductionAlias, Property, RevisionStatus, ServerId, TeamId};
use weft_ports::{Analytics, AnalyticsError, DeploymentStore, ServerStore};
use weft_testkit::{deployment_store::revision, traced_through};

use super::*;
use crate::http::tests::state;
use crate::state::InMemory;

const DAY: Duration = Duration::from_secs(24 * 3600);

/// A control plane whose teams `team_a` and `team_b` each have a server that calls and an app in production, at one in
/// the morning in UTC.
async fn control_plane() -> (AppState<InMemory>, Arc<ManualClock>) {
    let mut state = state();
    let clock = Arc::new(ManualClock::at(20_446 * 86_400_000 + 3_600_000));
    state.clock = clock.clone();
    for (team, name) in [("team_a", "shop"), ("team_b", "blog")] {
        let new = NewProject {
            name: name.to_owned(),
            repo: "acme/shop".to_owned(),
            root_directory: None,
            production_branch: None,
            dockerfile_path: None,
            node_version: None,
        };
        let project = state.projects().create(&TeamId::parse(team).unwrap(), &new).await.unwrap();
        let live = revision(&format!("rev_{name}"), project.id.as_str(), RevisionStatus::Ready, 1);
        let alias = ProductionAlias::from_parts(Some(live.id.clone()), Vec::new(), 1, 1, false);
        state.deployments.add_revision(live).await.unwrap();
        state.deployments.save_alias(&project.id, &alias, 0).await.unwrap();
    }
    call(&state).await;
    (state, clock)
}

/// Each team's server calls in.
async fn call(state: &AppState<InMemory>) {
    for (team, server) in [("team_a", "srv_a"), ("team_b", "srv_b")] {
        let (team, server) = (TeamId::parse(team).unwrap(), ServerId::parse(server).unwrap());
        let report = AgentReport::new("0.1.0", Some(4_096));
        assert_eq!(state.servers.seen(&server, &team, &report, state.clock.now()).await, Ok(true));
    }
}

/// What was sent so far, once what was left on the side is done.
async fn sent(heard: &RecordingAnalytics) -> Vec<Captured> {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    heard.captured()
}

#[tokio::test]
async fn two_control_planes_on_one_store_say_each_team_once_a_day() {
    let (state, clock) = control_plane().await;
    let heard = RecordingAnalytics::default();
    let one = state.with_analytics(heard.clone());
    let other = one.clone();
    tokio::join!(pass(&one), pass(&other));
    pass(&one).await;
    assert_eq!(sent(&heard).await.len(), 2, "one for each team");
    clock.advance(DAY);
    call(&one).await;
    tokio::join!(pass(&one), pass(&other));
    assert_eq!(sent(&heard).await.len(), 4, "the next day has its own");
}

/// All an event carries is compared, so one that also held a login, an app's name or an address fails here.
#[tokio::test]
async fn an_event_goes_under_its_teams_id_and_says_its_three_things_as_text_with_the_tags_on_every_event() {
    let (state, _) = control_plane().await;
    let heard = RecordingAnalytics::default();
    let state = state.with_analytics(heard.clone());
    pass(&state).await;
    let said = sent(&heard).await;
    let mut properties: BTreeMap<String, Property> = [
        ("app", "weft"),
        ("environment", "production"),
        ("live_apps", "1"),
        ("paying", "false"),
        ("product", "weft"),
        ("servers", "1"),
    ]
    .map(|(name, value)| (name.to_owned(), value.into()))
    .into();
    properties.insert("release".to_owned(), Property::release(weft_contracts::release()));
    for event in &said {
        assert_eq!(event.event, "team_active");
        assert_eq!(event.properties, properties);
        assert_eq!(event.numbers, BTreeMap::new());
    }
    // Whatever analytics know a team by, these are under it as every other event is.
    for team in ["team_a", "team_b"] {
        state.capture(&TeamId::parse(team).unwrap(), "any", BTreeMap::new());
    }
    let any = sent(&heard).await.split_off(said.len());
    let under = |events: &[Captured]| events.iter().map(|e| e.distinct_id.clone()).collect::<Vec<_>>();
    assert_eq!(under(&said), under(&any));
}

#[tokio::test]
async fn an_event_that_is_not_sent_is_not_tried_again_that_day() {
    #[derive(Clone, Default)]
    struct Down(Arc<AtomicUsize>);
    impl Analytics for Down {
        async fn capture(&self, _: Vec<Captured>) -> Result<(), AnalyticsError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(AnalyticsError::Unavailable("connection refused".to_owned()))
        }
    }
    let (state, _) = control_plane().await;
    let down = Down::default();
    let state = state.with_analytics(down.clone());
    pass(&state).await;
    pass(&state).await;
    sent(&RecordingAnalytics::default()).await;
    assert_eq!(down.0.load(Ordering::SeqCst), 2, "one try for each team");
}

/// The lines `pass` wrote that say something went wrong.
async fn wrong_in_a_pass(state: &AppState<InMemory>) -> Vec<String> {
    let ((), said) = traced_through(pass(state)).await;
    said.iter().filter(|line| line.level == "ERROR").map(|line| line.message().to_owned()).collect()
}

#[tokio::test]
async fn a_read_that_fails_is_logged_and_leaves_every_team_to_the_next_look() {
    let (state, _) = control_plane().await;
    let heard = RecordingAnalytics::default();
    let state = state.with_analytics(heard.clone());
    let a = TeamId::parse("team_a").unwrap();
    state.servers.fail_list(&a, true);
    assert_eq!(wrong_in_a_pass(&state).await, ["no team was looked at for whether it is active"]);
    assert_eq!(sent(&heard).await, []);
    state.servers.fail_list(&a, false);
    assert_eq!(wrong_in_a_pass(&state).await, [""; 0]);
    assert_eq!(sent(&heard).await.len(), 2);
}

#[tokio::test]
async fn a_team_whose_day_cannot_be_taken_keeps_no_other_waiting() {
    let (state, clock) = control_plane().await;
    let heard = RecordingAnalytics::default();
    let state = state.with_analytics(heard.clone());
    let day = format!("team_a/{}", clock.now().date());
    state.idempotency.fail_take(&day, true);
    let wrong = ["the day of an active team could not be taken"];
    assert_eq!(wrong_in_a_pass(&state).await, wrong);
    assert_eq!(sent(&heard).await.len(), 1, "team_b, which comes after it");
    state.idempotency.fail_take(&day, false);
    assert_eq!(wrong_in_a_pass(&state).await, [""; 0]);
    assert_eq!(sent(&heard).await.len(), 2);
}

#[tokio::test]
async fn without_analytics_no_day_is_taken() {
    let (state, _) = control_plane().await;
    pass(&state).await;
    let heard = RecordingAnalytics::default();
    pass(&state.with_analytics(heard.clone())).await;
    assert_eq!(sent(&heard).await.len(), 2);
}

/// Every merge starts the control plane again: a loop that waited a day first would never look.
#[tokio::test(start_paused = true)]
async fn a_control_plane_looks_within_ten_minutes_of_its_start_and_hourly_from_then_on() {
    let (state, clock) = control_plane().await;
    let heard = RecordingAnalytics::default();
    let state = state.with_analytics(heard.clone());
    let running = tokio::spawn(run(state.clone()));
    tokio::time::sleep(Duration::from_secs(10 * 60)).await;
    assert_eq!(sent(&heard).await.len(), 2);
    clock.advance(DAY);
    call(&state).await;
    tokio::time::sleep(Duration::from_secs(3600)).await;
    assert_eq!(sent(&heard).await.len(), 4);
    running.abort();
}
