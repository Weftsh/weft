//! `agent-updates.feature` (decision 0069): servers played through the agent API, each claiming as its agent would,
//! on the version it runs and saying it can update itself; the operator's `weft agents` against the control plane.

use std::collections::BTreeSet;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_application::ServerKeys;
use weft_contracts::{AgentHello, AppsSilent, Claimed, RolloutView, Update, WentBack};
use weft_domain::{AgentReport, ProjectSlug, ServerId, TeamId};
use weft_ports::{Clock, ProjectStore, ServerStore};

use super::projects::weft;
use crate::world::{AGENT_TOKEN, TOKEN, Weft};

/// A server a scenario plays: its team, the agent version it runs, and the one it called in on first.
#[derive(Debug, Clone)]
struct Played {
    id: String,
    team: TeamId,
    runs: String,
    before: String,
}

/// The servers a scenario plays, and what the rollout told them.
#[derive(Debug, Default)]
pub(crate) struct Fleet {
    servers: Vec<Played>,
    /// Every server told to take the release so far.
    told: BTreeSet<String>,
    /// What each server was told at the last round of claims.
    last_round: Vec<(String, Option<Update>)>,
    /// The server that went back from the release, or said that it broke its apps.
    went_back: Option<String>,
    /// What it was told as it said so.
    answered: Option<Update>,
}

#[given(expr = "the control plane is running and names release {string}")]
async fn names_release(world: &mut Weft, release: String) {
    world.release = Some(release);
    super::projects::start_control_plane(world, false, false).await;
}

/// Servers whose agents have called in before, as every server does on each claim: known to the control plane, on
/// `version`, able to update themselves.
#[given(regex = r#"^(\d+) servers? (?:has|have) called in on agent "(.+)"$"#)]
async fn servers_called_in(world: &mut Weft, count: usize, version: String) {
    servers_of_teams(world, count, 1, version).await;
}

/// The same, shared out among `teams`, the operator's own the first of them.
#[given(regex = r#"^(\d+) servers of (\d+) teams have called in on agent "(.+)"$"#)]
async fn servers_of_teams(world: &mut Weft, count: usize, teams: usize, version: String) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    let now = world.clock.as_ref().expect("the control plane has a clock").now();
    let fleet = world.fleet.get_or_insert_with(Fleet::default);
    for n in 0..count {
        let id = format!("srv_{n:03}");
        let team = match n % teams {
            0 => TeamId::first(),
            other => TeamId::parse(&format!("team_{other}")).unwrap(),
        };
        let report = AgentReport { updates_itself: true, ..AgentReport::new(&version, None) };
        state.servers.seen(&ServerId::parse(&id).unwrap(), &team, &report, now).await.unwrap();
        fleet.servers.push(Played { id, team, runs: version.clone(), before: version.clone() });
    }
}

#[when("every server claims work")]
#[given("every server has claimed work")]
async fn every_server_claims(world: &mut Weft) {
    let servers = fleet(world).servers.clone();
    let mut round = Vec::new();
    for Played { id, runs, .. } in servers {
        let update = claim(world, &id, &runs, None, None).await;
        round.push((id, update));
    }
    let fleet = fleet(world);
    for (server, update) in &round {
        if matches!(update, Some(Update::Take { .. })) {
            fleet.told.insert(server.clone());
        }
    }
    fleet.last_round = round;
}

/// Each server claims as time goes by, as it does all along: one that was quiet for minutes would not be moved.
#[when(regex = r"^(\d+) minutes? pass(?:es)?, every server claiming work$")]
async fn minutes_pass(world: &mut Weft, minutes: u64) {
    for _ in 0..minutes {
        world.clock.as_ref().expect("the control plane has a clock").advance(Duration::from_secs(60));
        every_server_claims(world).await;
    }
}

/// The same, each server moving its agent as it is told to.
#[when(regex = r"^(\d+) minutes pass, every server doing as it is told$")]
async fn minutes_pass_as_told(world: &mut Weft, minutes: u64) {
    for _ in 0..minutes {
        minutes_pass(world, 1).await;
        let fleet = fleet(world);
        for (server, (_, told)) in fleet.servers.iter_mut().zip(&fleet.last_round) {
            match told {
                Some(Update::Take { version, .. }) => server.runs.clone_from(version),
                Some(Update::GoBack) => server.runs.clone_from(&server.before),
                Some(Update::Unknown) | None => {}
            }
        }
    }
}

#[given(expr = "the servers told to take it claim work on agent {string}")]
#[when(expr = "the servers told to take it claim work on agent {string}")]
async fn told_servers_claim_on(world: &mut Weft, version: String) {
    let told: Vec<String> = fleet(world).told.iter().cloned().collect();
    for server in told {
        assert_eq!(
            claim(world, &server, &version, None, None).await,
            None,
            "{server} runs the release: told nothing"
        );
        let fleet = fleet(world);
        if let Some(played) = fleet.servers.iter_mut().find(|played| played.id == server) {
            played.runs.clone_from(&version);
        }
    }
}

#[when(
    regex = r#"^one server told to take it claims work on agent "(.+)", saying it went back from "(.+)" because "(.+)"$"#
)]
async fn one_goes_back(world: &mut Weft, runs: String, from: String, why: String) {
    let server = fleet(world).told.iter().next().cloned().expect("a server was told to take the release");
    let went_back = WentBack { version: from.into(), why: why.into(), unanswered: false };
    assert_eq!(claim(world, &server, &runs, Some(went_back), None).await, None);
    fleet(world).went_back = Some(server);
}

#[when(
    regex = r#"^one server that took it claims work on agent "(.+)", saying that (\d+) apps? stopped answering$"#
)]
async fn one_says_its_apps_are_silent(world: &mut Weft, runs: String, apps: usize) {
    one_says(world, runs, (0..apps).map(|n| format!("prj_{n}")).collect()).await;
}

#[when(
    regex = r#"^one server that took it claims work on agent "(.+)", saying that the app of (\S+) stopped answering$"#
)]
async fn one_says_the_app_of(world: &mut Weft, runs: String, name: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let name = ProjectSlug::parse(&name).unwrap();
    let project = state.projects.find(&TeamId::first(), &name).await.unwrap().expect("no such project");
    one_says(world, runs, vec![project.id.to_string()]).await;
}

async fn one_says(world: &mut Weft, runs: String, projects: Vec<String>) {
    let server = fleet(world).told.iter().next().cloned().expect("a server was told to take the release");
    let projects: Vec<_> = projects.iter().map(|id| id.as_str().into()).collect();
    let silent = AppsSilent { version: runs.as_str().into(), projects: projects.into() };
    let answered = claim(world, &server, &runs, None, Some(silent)).await;
    let fleet = fleet(world);
    fleet.went_back = Some(server);
    fleet.answered = answered;
}

#[then(expr = "its team's activity log says once {string}")]
async fn its_team_reads_once(world: &mut Weft, text: String) {
    let outcome = weft(world, "weft activity", TOKEN).await;
    assert_eq!(outcome.stdout.matches(&text).count(), 1, "{text:?} once in:\n{}", outcome.stdout);
}

#[then(regex = r"^`weft agents rollout` says that (\d+) app stopped answering, and does not name (\S+)$")]
async fn rollout_names_no_app(world: &mut Weft, apps: usize, name: String) {
    let text = weft(world, "weft agents rollout", TOKEN).await.stdout;
    assert!(text.contains(&format!("{apps} app(s) that answered before it no longer do")), "{text}");
    assert!(!text.contains(&name) && !text.contains("prj_"), "{text}");
}

#[then("that server is told to go back")]
fn that_server_goes_back(world: &mut Weft) {
    assert_eq!(fleet(world).answered, Some(Update::GoBack));
}

#[then(regex = r#"^every server of (its team|the other teams) runs agent "(.+)"$"#)]
fn every_server_of_a_team_runs(world: &mut Weft, whose: String, version: String) {
    let fleet = fleet(world);
    let its = |p: &&Played| Some(&p.id) == fleet.went_back.as_ref();
    let its = fleet.servers.iter().find(its).expect("one said its apps are silent").team.clone();
    let of: Vec<_> = fleet.servers.iter().filter(|p| (p.team == its) == (whose == "its team")).collect();
    assert!(!of.is_empty() && of.iter().all(|p| p.runs == version), "{:?}", fleet.servers);
}

#[then(regex = r#"^(\d+|no) servers? (?:is|are) told to take release "(.+)"$"#)]
fn told_this_round(world: &mut Weft, count: String, release: String) {
    let fleet = fleet(world);
    let told = fleet.last_round.iter().filter(|(_, update)| takes(update.as_ref(), &release)).count();
    assert_eq!(told, if count == "no" { 0 } else { count.parse().unwrap() }, "{:?}", fleet.last_round);
}

#[then(regex = r#"^(\d+) servers? (?:has|have) been told to take release "(.+)"$"#)]
fn told_so_far(world: &mut Weft, count: usize, _release: String) {
    assert_eq!(fleet(world).told.len(), count);
}

#[then(regex = r#"^`weft agents rollout` says "(.+)" is at (?:the )?(canary|early|all)$"#)]
async fn rollout_is_at(world: &mut Weft, release: String, stage: String) {
    let view = rollout(world).await;
    assert_eq!(view.release, release);
    assert_eq!(view.stage.as_deref(), Some(stage.as_str()), "{view:?}");
    assert!(!view.halted, "{view:?}");
    let text = weft(world, "weft agents rollout", TOKEN).await;
    assert!(text.stdout.starts_with(&format!("{release} reaches")), "{}", text.stdout);
}

#[then(expr = "`weft agents rollout` says it waits as {string}")]
async fn rollout_waits(world: &mut Weft, waiting: String) {
    assert_eq!(rollout(world).await.waiting.as_deref(), Some(waiting.as_str()));
    let text = weft(world, "weft agents rollout", TOKEN).await;
    assert!(text.stdout.contains(&format!("Waiting: {waiting}.")), "{}", text.stdout);
}

#[then(regex = r#"^`weft agents rollout` says it halted because (?:a server|it was) "(.+)"$"#)]
pub(super) async fn rollout_halted_because(world: &mut Weft, why: String) {
    let view = rollout(world).await;
    assert!(view.halted, "{view:?}");
    assert!(view.halted_because.as_deref().is_some_and(|said| said.contains(&why)), "{view:?}");
    let text = weft(world, "weft agents rollout", TOKEN).await;
    assert!(text.stdout.contains("is halted") && text.stdout.contains(&why), "{}", text.stdout);
}

#[then(expr = "a server that took it, claiming work on agent {string}, is told to go back")]
async fn took_it_goes_back(world: &mut Weft, runs: String) {
    let fleet = fleet(world);
    let server = fleet.told.iter().find(|s| Some(*s) != fleet.went_back.as_ref()).cloned();
    let server = server.expect("another server took the release");
    assert_eq!(claim(world, &server, &runs, None, None).await, Some(Update::GoBack));
}

#[then("a server that never took it is told nothing")]
async fn never_took_it(world: &mut Weft) {
    let fleet = fleet(world);
    let Played { id, runs, .. } =
        fleet.servers.iter().find(|p| !fleet.told.contains(&p.id)).cloned().unwrap();
    assert_eq!(claim(world, &id, &runs, None, None).await, None);
}

fn fleet(world: &mut Weft) -> &mut Fleet {
    world.fleet.get_or_insert_with(Fleet::default)
}

fn takes(update: Option<&Update>, release: &str) -> bool {
    matches!(update, Some(Update::Take { version, .. }) if version == release)
}

/// `server`'s agent asks for work on `runs`, as it does every few seconds; what it is told about its agent.
async fn claim(
    world: &Weft,
    server: &str,
    runs: &str,
    went_back: Option<WentBack>,
    apps_silent: Option<AppsSilent>,
) -> Option<Update> {
    let hello = AgentHello {
        server: server.into(),
        version: Some(runs.into()),
        memory_mb: None,
        cpus: None,
        arch: None,
        address: None,
        folder: None,
        missing: Vec::new().into(),
        wait_seconds: None,
        routes: None,
        updates_itself: true,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        went_back,
        apps_silent,
        moves: Vec::new().into(),
        runs: false,
        builds_ahead: false,
        takes_folders: false,
        takes_memory: false,
        runs_services: false,
        spreads: false,
        plain_processes: false,
        router_key: None,
        bucket_away: None,
        router_version: None,
        routes_unread: None,
    };
    let body = super::placement::agent_call_with(
        world,
        key_of(world, server),
        "POST",
        "/v1/agent/claim".to_owned(),
        Some(serde_json::to_value(hello).unwrap()),
    );
    let claimed: Claimed = serde_json::from_str(&body.await).unwrap();
    claimed.update
}

/// The key `server` calls with: its own where it is another team's than the operator's.
fn key_of(world: &Weft, server: &str) -> String {
    let played = world.fleet.as_ref().and_then(|fleet| fleet.servers.iter().find(|p| p.id == server));
    let Some(played) = played.filter(|p| p.team != TeamId::first()) else { return AGENT_TOKEN.to_owned() };
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = ServerId::parse(server).unwrap();
    ServerKeys { auth: state.server_keys.as_ref() }.issue(&played.team, &id)
}

pub(super) async fn rollout(world: &Weft) -> RolloutView {
    let outcome = weft(world, "weft agents rollout --json", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    serde_json::from_str(&outcome.stdout).unwrap()
}
