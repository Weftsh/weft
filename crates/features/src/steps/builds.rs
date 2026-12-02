//! `builds.feature`: a real agent (in-process, real `sh`) against the scenario's control plane, with a fixture
//! repository standing in for GitHub.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_fakes::FixtureSource;
use weft_adapter_process::ShellRunner;
use weft_agent::{Agent, Config};
use weft_domain::ServerId;
use weft_testkit::TempDir;

use super::projects::weft;
use crate::world::{AGENT_TOKEN, TOKEN, Weft};

#[given(regex = r#"^the repository (\S+) builds with "(.+)"$"#)]
fn the_repository_builds_with(world: &mut Weft, repo: String, command: String) {
    let config = serde_json::json!({ "buildCommand": command }).to_string();
    world.repository = Some((repo, vec![("vercel.json".to_owned(), config)]));
}

#[given("a server is connected")]
fn a_server_is_connected(world: &mut Weft) {
    let data = TempDir::new("features-agent");
    let config = Config {
        control_plane: world.api.clone().expect("the control plane is not running"),
        token: AGENT_TOKEN.to_owned(),
        server: ServerId::parse("srv_1").unwrap(),
        data_dir: data.path().to_path_buf(),
        poll: Duration::from_millis(10),
        build_timeout: Duration::from_secs(30),
        git_base: "unused".to_owned(),
    };
    let (repo, files) = world.repository.clone().unwrap_or_else(|| ("acme/shop".to_owned(), Vec::new()));
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let source = FixtureSource::new(&repo, &files);
    world.agent = Some(Arc::new(Agent::new(config, Box::new(source), Box::new(ShellRunner))));
    world.agent_data = Some(data);
}

#[when("the server takes its next job")]
async fn the_server_takes_its_next_job(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let done = tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
    world.done = Some(done);
}

#[then("the server built it and reported back")]
fn it_built_and_reported(world: &mut Weft) {
    let done = world.done.clone().flatten().expect("the server had no job");
    assert_eq!((done.outcome, done.reported), (Ok(()), true));
}

#[then(expr = "the build on the server has {string}")]
async fn the_build_has(world: &mut Weft, file: String) {
    let state = world.control_plane.as_ref().unwrap();
    let project = state.projects().get(&state.team, "shop").await.unwrap();
    let latest = state.deployments().list(&project.id).await.unwrap().revisions.remove(0);
    let data = world.agent_data.as_ref().unwrap().path();
    let path = data.join("builds").join(project.id.as_str()).join(latest.id.as_str()).join(&file);
    assert!(path.is_file(), "{} is missing", path.display());
}

#[then(expr = "the server reported {string}")]
fn the_server_reported(world: &mut Weft, text: String) {
    let done = world.done.clone().flatten().expect("the server had no job");
    let reason = done.outcome.expect_err("the build succeeded");
    assert!(reason.contains(&text) && done.reported, "{reason}");
}

#[then(expr = "`weft deployments list shop` shows the latest deployment as {string}")]
async fn the_list_shows(world: &mut Weft, status: String) {
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    let latest = outcome.stdout.lines().nth(1).unwrap_or_default().to_owned();
    assert!(latest.contains(&status), "{}", outcome.stdout);
}

#[then("nothing is in production")]
async fn nothing_in_production(world: &mut Weft) {
    let state = world.control_plane.as_ref().unwrap();
    let project = state.projects().get(&state.team, "shop").await.unwrap();
    assert_eq!(state.deployments().list(&project.id).await.unwrap().production, None);
}

#[then("it had nothing to do")]
fn it_had_nothing_to_do(world: &mut Weft) {
    assert_eq!(world.done, Some(None));
}
