//! `build-servers.feature` (decision 0094): servers played through the agent API, one of them an agent that says it
//! builds for other servers, and what each is handed and reports.

use cucumber::{given, then, when};
use weft_contracts::Work;

use super::placement::{agent_call, ask_as, ask_for_work};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// Every agent of today builds for others: whether its server does is its labels' to say.
#[given(expr = "{word}, with {int} MB and nothing labelled by hand, calls in")]
#[given(expr = "a build server, {word}, with {int} MB calls in")]
async fn a_build_server_calls_in(world: &mut Weft, server: String, memory_mb: u64) {
    world.other_servers.push((server.clone(), memory_mb));
    world.build_servers.push(server.clone());
    assert_eq!(ask_for_work(world, &server).await.job, None, "it calls in before there is anything for it");
}

#[given(expr = "{word} says its processor is {word}")]
async fn says_its_processor(world: &mut Weft, server: String, kind: String) {
    does_not_say_its_processor(world, server.clone()).await;
    world.processor_kinds.push((server.clone(), kind));
    assert_eq!(ask_for_work(world, &server).await.job, None, "it says so before there is anything for it");
}

#[given(expr = "{word} does not say its processor")]
async fn does_not_say_its_processor(world: &mut Weft, server: String) {
    world.processor_kinds.retain(|(id, _)| id != &server);
    assert_eq!(ask_for_work(world, &server).await.job, None, "it calls in before there is anything for it");
}

/// The build `server` was last handed, whether it builds it ahead, and for which repository.
fn handed(world: &Weft) -> (bool, String) {
    let job = world.claimed.clone().and_then(|c| c.job).expect("it was given nothing");
    let Work::Build { ahead, repo, .. } = job.work else { panic!("a build, not {:?}", job.work) };
    (ahead, repo)
}

#[then(expr = "{word} is given the build of {word} to build ahead")]
fn is_given_a_build_ahead(world: &mut Weft, _server: String, project: String) {
    assert_eq!(handed(world), (true, format!("acme/{project}")));
}

#[then(expr = "{word} is given the build of {word} to run")]
fn is_given_a_build_to_run(world: &mut Weft, _server: String, project: String) {
    assert_eq!(handed(world), (false, format!("acme/{project}")));
}

/// `server` reports the job it was last handed, as its agent would.
async fn reports(world: &mut Weft, server: &str, report: serde_json::Value) {
    let job = world.given.remove(server).expect("it was given nothing");
    let mut body = serde_json::json!({ "server": server });
    if let (Some(body), Some(report)) = (body.as_object_mut(), report.as_object()) {
        body.extend(report.clone());
    }
    agent_call(world, "POST", format!("/v1/agent/jobs/{}/report", job.id), Some(body)).await;
}

/// `server` builds the oldest deploy there is for it, which is one of `project`.
async fn takes(world: &mut Weft, server: &str, project: &str) {
    world.claimed = Some(ask_for_work(world, server).await);
    assert_eq!(handed(world), (false, format!("acme/{project}")));
}

#[given(expr = "{word} runs {word}")]
async fn runs_an_app(world: &mut Weft, server: String, project: String) {
    weft(world, &format!("weft deploy {project}"), TOKEN).await;
    takes(world, &server, &project).await;
    reports_done(world, server).await;
}

#[given(expr = "{word} runs {word}, built on {word}")]
async fn runs_an_app_built_on(world: &mut Weft, server: String, project: String, builder: String) {
    weft(world, &format!("weft deploy {project}"), TOKEN).await;
    assert_eq!(ask_for_work(world, &server).await.job, None, "it waits for the build");
    assert!(ask_for_work(world, &builder).await.job.is_some());
    reports_done(world, builder).await;
    takes(world, &server, &project).await;
    reports_done(world, server).await;
}

#[given(expr = "{word} is building {word}")]
async fn is_building(world: &mut Weft, server: String, project: String) {
    weft(world, &format!("weft deploy {project}"), TOKEN).await;
    takes(world, &server, &project).await;
}

#[given(expr = "{word} is running a one-off command of {word}")]
async fn is_running_a_command(world: &mut Weft, server: String, project: String) {
    weft(world, &format!("weft run --detach {project} true"), TOKEN).await;
    let claimed = ask_as(world, &server, true).await;
    assert!(matches!(claimed.job.as_ref().map(|job| &job.work), Some(Work::Run { .. })), "{claimed:?}");
}

#[given(expr = "{word} reports the build done")]
#[when(expr = "{word} reports the build done")]
async fn reports_done(world: &mut Weft, server: String) {
    reports(world, &server, serde_json::json!({ "succeeded": true })).await;
}

#[when(expr = "{word} reports the build failed with {string}")]
async fn reports_failed(world: &mut Weft, server: String, why: String) {
    reports(world, &server, serde_json::json!({ "succeeded": false, "detail": why })).await;
}

/// A Dockerfile beside the app's Procfile, which the Procfile wins over: its build warns of it.
#[given(regex = r"^the repository \S+ also has a Dockerfile$")]
fn also_has_a_dockerfile(world: &mut Weft) {
    let (_, mut files) = world.repository.clone().expect("the repository has no files yet");
    files.push(("Dockerfile".to_owned(), "FROM node:22-alpine\nCMD [\"node\", \"server.js\"]\n".to_owned()));
    let committed: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    world.source.as_ref().expect("no server is connected").commit(&committed);
}
