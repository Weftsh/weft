//! `demo.feature`: the demo team, asked over HTTP as a browser that carries its cookie does.

use cucumber::{given, then, when};
use serde_json::{Value, json};

use super::projects::start_control_plane;
use crate::world::{Outcome, Weft};

const COOKIE: &str = "weft_session=demo_look-around";

#[given("the control plane is running with its demo on")]
async fn with_its_demo_on(world: &mut Weft) {
    start_control_plane(world, true, false).await;
    let mut state = world.control_plane.as_deref().expect("it was just started").clone();
    let listener = super::down::listener();
    let api = format!("http://{}", listener.local_addr().unwrap());
    state.demo.on = true;
    state.public_url.clone_from(&api);
    world.serving = Some(super::down::serve(listener, state.clone()));
    world.api = Some(api);
    world.control_plane = Some(Box::new(state));
}

/// Asks as the demo's browser, from the control plane's own pages; what it was answered is the scenario's last outcome:
/// its status, the team the answer names, and its body.
async fn ask(world: &mut Weft, path: String, create: Option<Value>) {
    let api = world.api.clone().expect("no control plane is running");
    let answered = tokio::task::spawn_blocking(move || {
        let http: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let answer = match create {
            Some(body) => http
                .post(format!("{api}{path}"))
                .header("cookie", COOKIE)
                .header("origin", &api)
                .header("content-type", "application/json")
                .send(body.to_string()),
            None => http.get(format!("{api}{path}")).header("cookie", COOKIE).call(),
        };
        let (head, mut body) = answer.expect("the control plane did not answer").into_parts();
        let team = head.headers.get("x-weft-team").and_then(|team| team.to_str().ok()).unwrap_or_default();
        let code = i32::from(head.status.as_u16());
        Outcome { code, stdout: body.read_to_string().unwrap(), stderr: team.to_owned() }
    });
    world.last = Some(answered.await.unwrap());
}

#[when("a browser in the demo asks who it is")]
async fn asks_who_it_is(world: &mut Weft) {
    ask(world, "/v1/me".to_owned(), None).await;
}

#[when(expr = "a browser in the demo creates the project {string}")]
async fn creates_a_project(world: &mut Weft, name: String) {
    let project = json!({"name": name, "repo": format!("acme/{name}")});
    ask(world, "/v1/projects".to_owned(), Some(project)).await;
}

/// The project whose newest build failed, in the list of projects that was answered last.
fn failed(world: &Weft) -> Value {
    let projects: Vec<Value> = serde_json::from_str(&world.last().stdout).expect("not a list");
    projects.into_iter().find(|project| project["newest"]["status"] == "failed").expect("no build failed")
}

#[when("a browser in the demo looks for a project whose newest build failed")]
async fn looks_for_a_failed_build(world: &mut Weft) {
    ask(world, "/v1/projects".to_owned(), None).await;
}

#[then(expr = "the demo's project {string} has the failed build")]
fn has_the_failed_build(world: &mut Weft, name: String) {
    assert_eq!(failed(world)["name"], json!(name));
}

#[when("a browser in the demo reads that build's log")]
async fn reads_its_log(world: &mut Weft) {
    let project = failed(world);
    let (name, id) = (project["name"].as_str().unwrap(), project["newest"]["id"].as_str().unwrap());
    ask(world, format!("/v1/projects/{name}/deployments/{id}/logs"), None).await;
}

#[then(expr = "the log ends in {string}")]
fn the_log_ends_in(world: &mut Weft, reason: String) {
    let log: Value = serde_json::from_str(&world.last().stdout).expect("not JSON");
    let last = log["lines"].as_array().and_then(|lines| lines.last()).expect("an empty log");
    assert!(last["text"].as_str().unwrap().contains(&reason), "{last}");
}

#[then(expr = "it is answered for the team {string}")]
fn answered_for(world: &mut Weft, team: String) {
    let last = world.last();
    let who: Value = serde_json::from_str(&last.stdout).expect("not JSON");
    assert_eq!((last.code, last.stderr.as_str()), (200, team.as_str()), "{last:?}");
    assert_eq!(who["team"], json!(team), "{who}");
}

#[then(expr = "it is told {string}")]
fn is_told(world: &mut Weft, words: String) {
    assert!(world.last().stdout.contains(&words), "{:?}", world.last());
}

#[then(expr = "it is refused, and told {string}")]
fn is_refused(world: &mut Weft, words: String) {
    assert_eq!(world.last().code, 403, "{:?}", world.last());
    is_told(world, words);
}

#[then("it is told where to sign in with GitHub")]
fn is_told_where_to_sign_in(world: &mut Weft) {
    let at = format!("{}/v1/auth/github", world.api.as_deref().unwrap());
    is_told(world, at);
}

#[then("it is told that it is not signed in")]
fn is_not_signed_in(world: &mut Weft) {
    assert_eq!(world.last().code, 401, "{:?}", world.last());
    is_told(world, "not signed in".to_owned());
}
