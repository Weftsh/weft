//! `autoscaling.feature`'s apps that move to even servers out (decision 0246): servers played through the agent API, each
//! saying the steps of a move as its agent would, and the autoscaler looking on after each.

use std::time::Duration;

use cucumber::gherkin::Step;
use cucumber::{given, then, when};
use weft_contracts::{MissingBuild, MoveReached, MoveReport, Work};
use weft_domain::{Move, TeamId};
use weft_ports::MoveStore;

use super::autoscaling_load::{COMMIT, calls_in, deployed_on};
use super::clouds::created;
use super::placement::{agent_call, ask_for_work, claim, hello_of};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// A server by its id, or as "the server Weft made".
fn named(world: &Weft, server: &str) -> String {
    if server == "the server Weft made" { created(world) } else { server.to_owned() }
}

#[given(regex = r"^(srv_\w+|the server Weft made), with (\d+) MB, runs (\w+) and (\w+)$")]
async fn runs_both(world: &mut Weft, server: String, memory_mb: u64, first: String, second: String) {
    let server = named(world, &server);
    calls_in(world, &server, memory_mb, 2).await;
    for project in [first, second] {
        runs_another(world, server.clone(), project).await;
    }
}

#[given(regex = r"^(srv_\w+|the server Weft made) runs (\w+) too$")]
async fn runs_another(world: &mut Weft, server: String, project: String) {
    let server = named(world, &server);
    made(world, &project).await;
    deployed_on(world, &format!("weft deploy {project}"), &project, &server, Some(COMMIT)).await;
}

#[given(regex = r"^(srv_\w+) runs the previews of (\w+) and (\w+)$")]
async fn runs_previews(world: &mut Weft, server: String, first: String, second: String) {
    for project in [first, second] {
        let command = format!("weft deploy {project} --branch feature/login");
        deployed_on(world, &command, &project, &server, Some(COMMIT)).await;
    }
}

#[given(regex = r"^(srv_\w+) runs (\w+), deployed from the folder$")]
async fn runs_a_folder(world: &mut Weft, server: String, project: String) {
    made(world, &project).await;
    let command = format!("weft deploy {project} --folder .");
    deployed_on(world, &command, &project, &server, None).await;
}

/// `project`, made if it is not yet.
pub(super) async fn made(world: &mut Weft, project: &str) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    if state.projects().get(&TeamId::first(), project).await.is_err() {
        let made = weft(world, &format!("weft projects create {project} --repo acme/{project}"), TOKEN).await;
        assert_eq!(made.code, 0, "{made:?}");
    }
}

/// The one move whose app does not run on its new server yet.
async fn under_way(world: &Weft) -> Option<Move> {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let moving = state.servers.moving().await.unwrap();
    let mut under_way = moving.into_iter().filter(|m| m.phase.under_way());
    let first = under_way.next();
    assert_eq!(under_way.next(), None, "one at a time");
    first
}

/// Each server says how far it got with `moving`, as its agent does: the target has the build, the other one stopped the
/// app, and the target runs it.
async fn arrives(world: &Weft, moving: &Move) {
    use MoveReached::{Running, Staged, Stopped};
    for (server, reached) in [(&moving.to, Staged), (&moving.from, Stopped), (&moving.to, Running)] {
        let report = MoveReport { id: moving.id.as_str().into(), reached };
        let hello = hello_of(world, server.as_str());
        claim(world, weft_contracts::AgentHello { moves: vec![report].into(), ..hello }).await;
    }
    assert_eq!(under_way(world).await, None, "it runs there");
}

/// Five minutes go by, in which every server calls in.
async fn cooled_down(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(300));
    let servers: Vec<String> = world.other_servers.iter().map(|(id, _)| id.clone()).collect();
    for server in servers {
        ask_for_work(world, &server).await;
    }
}

async fn looks(world: &Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    for (_, look) in weft_control_plane::autoscaler::autoscale_every_team(state).await {
        let look = look.expect("the autoscaler could not look");
        assert!(look.failed.is_empty(), "the autoscaler could not do part of it: {:?}", look.failed);
    }
}

#[when(expr = "the autoscaler looks {int} times, 5 minutes apart, and each app it moves arrives")]
async fn looks_on(world: &mut Weft, times: u32) {
    for _ in 0..times {
        looks(world).await;
        if let Some(moving) = under_way(world).await {
            arrives(world, &moving).await;
        }
        cooled_down(world).await;
    }
}

/// The target says it has no build of the app, is given it to build again, and says that failed.
#[when(expr = "{word} cannot build the app that moves to it")]
async fn cannot_build(world: &mut Weft, server: String) {
    let moving = under_way(world).await.expect("an app is on its way");
    assert_eq!(moving.to.as_str(), server);
    let state = world.control_plane.clone().expect("the control plane is not running");
    let revisions = state.deployments().list(&moving.project).await.unwrap().revisions;
    let revision = revisions.first().expect("it was deployed").id.as_str().into();
    let missing = vec![MissingBuild { project: moving.project.as_str().into(), revision }];
    let hello = weft_contracts::AgentHello {
        missing: missing.into(),
        folder: Some("data-1".into()),
        ..hello_of(world, &server)
    };
    let claimed = claim(world, hello).await;
    let job = claimed.job.expect("it is given the build");
    assert!(matches!(job.work, Work::Build { .. }), "a build, not {:?}", job.work);
    let failed = serde_json::json!({ "server": server, "succeeded": false, "detail": "no space left" });
    agent_call(world, "POST", format!("/v1/agent/jobs/{}/report", job.id), Some(failed)).await;
    assert_eq!(under_way(world).await, None, "its move is cancelled");
}

#[then(regex = r"^`weft servers list` shows (\d+) apps? on (srv_\w+|the server Weft made)$")]
async fn shows_apps_on(world: &mut Weft, count: usize, server: String) {
    let server = named(world, &server);
    let outcome = weft(world, "weft servers list", TOKEN).await;
    let mut lines = outcome.stdout.lines().skip_while(|line| !line.starts_with(&format!("{server} ")));
    let apps = lines.nth(1).unwrap_or_default().trim().split("; ").next().unwrap_or_default();
    assert_eq!(apps.split(", ").count(), count, "{}", outcome.stdout);
}

#[then(expr = "it prints {string} {int} time(s)")]
fn prints_times(world: &mut Weft, text: String, times: usize) {
    let printed = &world.last().stdout;
    assert_eq!(printed.matches(&text).count(), times, "{printed}");
}

/// The sentences `weft clouds list` prints under an account at its limit, indented.
async fn sentences(world: &mut Weft) -> Vec<String> {
    let listed = weft(world, "weft clouds list", TOKEN).await;
    let under = listed.stdout.lines().skip_while(|line| !line.contains(" is at its limit of ")).skip(1);
    let said: Vec<String> = under.map_while(|line| line.strip_prefix("  ")).map(str::to_owned).collect();
    assert!(!said.is_empty(), "{}", listed.stdout);
    said
}

#[then("under it, indented, it says why apps stay, where <made> is the server Weft made:")]
async fn says_why_apps_stay(world: &mut Weft, step: &Step) {
    let text = step.docstring.clone().expect("this step needs a \"\"\" block");
    let expected = text.trim().replace("<made>", &created(world));
    assert_eq!(sentences(world).await, expected.lines().map(str::trim).collect::<Vec<_>>());
}

#[then("its JSON has the same sentences")]
async fn json_has_them(world: &mut Weft) {
    let listed: serde_json::Value = serde_json::from_str(&world.last().stdout).unwrap();
    assert_eq!(listed[0]["stays"], serde_json::json!(sentences(world).await), "{listed}");
}

#[then("the reason has the same sentences")]
async fn reason_has_them(world: &mut Weft) {
    let said = sentences(world).await.join(" ");
    let printed = &world.last().stdout;
    assert!(printed.contains(&format!(". {said}\n")), "{printed} lacks {said}");
}

#[then("running that drain empties the server Weft made")]
async fn the_drain_empties_it(world: &mut Weft) {
    let made = created(world);
    let drained = weft(world, &format!("weft servers drain {made}"), TOKEN).await;
    assert_eq!(drained.code, 0, "{drained:?}");
    let state = world.control_plane.clone().expect("the control plane is not running");
    let mut moved = 0;
    for _ in 0..6 {
        // The next app goes once the one before it runs there and the server it left forwards no more.
        if let Some(moving) = under_way(world).await {
            assert_eq!(moving.from.as_str(), made);
            arrives(world, &moving).await;
            moved += 1;
        }
        cooled_down(world).await;
        weft_control_plane::moving::step_every_team(&state).await;
    }
    assert_eq!(moved, 2, "both of its apps moved");
    let listed = weft(world, "weft servers list", TOKEN).await.stdout;
    let of_made = listed.lines().find(|line| line.starts_with(&format!("{made} ")));
    assert!(of_made.is_some_and(|line| line.contains(" draining ") && line.contains(" 0/")), "{listed}");
}
