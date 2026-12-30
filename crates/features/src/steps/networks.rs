//! `private-networks.feature` (decision 0167): the team's projects in networks, each app calling another at
//! `http://<project>.internal` as its own network would carry the call, to the caller port the agent gave its revision,
//! where the real router decides and signs (`networked` says what stands in for the network).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use weft_adapter_crypto::Ed25519Check;
use weft_contracts::{
    CALLERS_FILE, CALLERS_HELD_FILE, CallerClaims, CallerPorts, IDENTITY_SECONDS, Upstreams,
};
use weft_domain::network::Side;
use weft_domain::{ProjectSlug, TeamId, base64url};
use weft_ports::SignatureCheck as _;

use super::builds::through_the_router_with;
use super::comes_to::comes_to;
use super::https::ANSWERED_WITHIN;
use super::networked::{DEAF, KEY, Repositories, TOLD, calling_app};
use super::projects::weft;
use super::time_that_ran::Limit;
use crate::world::{TOKEN, Weft};

/// The public address of the scenario's server, so the zone names its apps.
const ADDRESS: &str = "95.217.0.10";

#[given(regex = r"^the repositories (.+) are apps that call other apps and say who called them$")]
fn apps_that_call(world: &mut Weft, repos: String) {
    let mut repositories = Repositories::default();
    for repo in repos.replace(" and ", ", ").split(", ") {
        let name = repo.rsplit('/').next().unwrap_or(repo);
        repositories.add(repo, &calling_app(name));
    }
    world.repositories = Some(repositories);
}

/// Its router serves HTTPS too, where it takes the channel from the team's other routers (decision 0167).
#[given("a server whose apps have networks of their own is connected")]
async fn a_server_with_networks(world: &mut Weft) {
    world.apps_have_networks = true;
    world.server_address = Some(ADDRESS.parse().unwrap());
    let authority = Arc::new(weft_adapter_fakes::TestCa::new().unwrap());
    super::builds::connect_a_server(world, Some(authority)).await;
}

/// Runs a command as `I ran` does: it must succeed.
async fn ran(world: &mut Weft, command: &str) {
    let outcome = weft(world, command, TOKEN).await;
    assert_eq!(outcome.code, 0, "`{command}` failed: {}", outcome.stderr);
    world.history.push((command.to_owned(), outcome));
}

/// The commands in a step that names several, each between backquotes.
fn commands(said: &str) -> Vec<&str> {
    said.split('`').skip(1).step_by(2).collect()
}

#[given(regex = r"^I ran `([^`]+)` and `([^`]+)`$")]
async fn ran_both(world: &mut Weft, first: String, second: String) {
    ran(world, &first).await;
    ran(world, &second).await;
}

#[given(regex = r"^I ran ((?:`[^`]+`(?:, | and )?)+), and the server took (?:each job|the job)$")]
#[when(regex = r"^I run ((?:`[^`]+`(?:, | and )?)+), and the server takes (?:each job|the job)$")]
async fn deployed_each(world: &mut Weft, said: String) {
    for command in commands(&said) {
        ran(world, command).await;
        let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
        let done = tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
        let done = done.unwrap_or_else(|| panic!("the server had no job after `{command}`"));
        assert_eq!((done.outcome, done.reported), (Ok(()), true), "`{command}`");
    }
}

/// The revision `project`'s `side` serves: its production, or the newest of a branch's previews.
pub(super) async fn revision(world: &Weft, project: &str, side: &str) -> (weft_domain::ProjectId, String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let found = state.projects().get(&TeamId::first(), project).await.unwrap();
    let listed = state.deployments().list(&found.id).await.unwrap();
    let revision = match side.strip_prefix("preview of ") {
        None => {
            listed.production.unwrap_or_else(|| panic!("{project} has nothing in production")).to_string()
        }
        Some(branch) => {
            let preview = listed.revisions.iter().find(|revision| revision.branch == branch);
            preview.unwrap_or_else(|| panic!("{project} has no preview of {branch}")).id.to_string()
        }
    };
    (found.id, revision)
}

/// The caller port the agent that keeps its files in `data` gave `revision`, once its router listens on it for that
/// revision.
async fn caller_port(data: &Path, revision: &str) -> u16 {
    let read = |file: &str| -> CallerPorts {
        std::fs::read(data.join(file))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    };
    let limit = Limit::of(ANSWERED_WITHIN);
    loop {
        let (given, held) = (read(CALLERS_FILE).ports, read(CALLERS_HELD_FILE).ports);
        if let Some(port) = given.iter().find(|port| port.revision == revision && held.contains(port)) {
            return port.port;
        }
        assert!(
            !limit.is_over(),
            "the router never listened for {revision}'s calls: the agent gave {given:?}, and it listens on {held:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// What `project`'s `side` is answered when it calls `host` at `path`, as its network brings the call to the router.
async fn call(world: &Weft, project: &str, side: &str, host: &str, path: &str) -> (u16, String) {
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    call_from(world, data, (project, side), host, path).await
}

/// The same, from where it runs on the server whose agent keeps its files in `data`.
pub(super) async fn call_from(
    world: &Weft,
    data: &Path,
    (project, side): (&str, &str),
    host: &str,
    path: &str,
) -> (u16, String) {
    let host = super::hosts::scoped_host(world, host).await;
    let (_, revision) = revision(world, project, side).await;
    let port = caller_port(data, &revision).await;
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let request = format!("GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let answer = String::from_utf8_lossy(&answer).into_owned();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((answer.as_str(), ""));
    let status = head.split(' ').nth(1).and_then(|code| code.parse().ok());
    (status.unwrap_or_else(|| panic!("the router answered no status: {answer}")), body.trim().to_owned())
}

#[then(regex = r#"^(\S+)'s (production|preview of \S+) gets "([^"]+)" from "http://([^/"]+)(/[^"]*)"$"#)]
async fn gets(world: &mut Weft, project: String, side: String, text: String, host: String, path: String) {
    assert_eq!(call(world, &project, &side, &host, &path).await, (200, text));
}

#[then(
    regex = r#"^(\S+)'s (production|preview of \S+) gets status (\d+) from "http://([^/"]+)(/[^"]*)", told "([^"]+)"$"#
)]
async fn gets_status(
    world: &mut Weft,
    project: String,
    side: String,
    status: u16,
    host: String,
    path: String,
    told: String,
) {
    let (got, body) = call(world, &project, &side, &host, &path).await;
    assert_eq!(got, status, "{body}");
    assert!(body.contains(&told), "{body:?} does not say {told:?}");
}

#[then(
    regex = r#"^(\S+)'s (production|preview of \S+) comes to get status (\d+) from "http://([^/"]+)(/[^"]*)", told "([^"]+)"$"#
)]
async fn comes_to_get_status(
    world: &mut Weft,
    project: String,
    side: String,
    status: u16,
    host: String,
    path: String,
    told: String,
) {
    let world = &*world;
    let calls = async || call(world, &project, &side, &host, &path).await;
    let place = format!("what {project} is answered");
    comes_to(ANSWERED_WITHIN, &place, calls, |(got, body)| *got == status && body.contains(&told)).await;
}

#[when(regex = r#"^(\S+)'s (production|preview of \S+) calls "http://([^/"]+)(/[^"]*)"$"#)]
async fn calls(world: &mut Weft, project: String, side: String, host: String, path: String) {
    world.answer = Some(call(world, &project, &side, &host, &path).await);
}

#[then(regex = r#"^(\S+)'s access log says "([^"]+)"$"#)]
async fn access_log_says(world: &mut Weft, project: String, text: String) {
    // The router counts by the minute, and the agent sends what it counted as it next takes a turn.
    let clock = world.clock.as_ref().expect("the control plane is not running");
    clock.advance(Duration::from_secs(60));
    let router = world.router_state.as_ref().expect("no server is connected");
    router.report_load(weft_ports::Clock::now(&**clock).as_millis()).unwrap();
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
    let outcome = weft(world, &format!("weft logs {project}"), TOKEN).await;
    let found = outcome.stdout.lines().any(|line| line.contains(&text) && line.contains("access"));
    assert!(found, "no line from access with {text:?} in: {}{}", outcome.stdout, outcome.stderr);
}

/// Every `x-weft-caller` `project`'s production was told, oldest first, and the key it was given.
async fn told(world: &Weft, project: &str) -> (Vec<String>, String) {
    let (id, revision) = revision(world, project, "production").await;
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let build = data.join("builds").join(id.as_str()).join(revision);
    let lines = std::fs::read_to_string(build.join(TOLD)).unwrap_or_default();
    let key = std::fs::read_to_string(build.join(KEY)).unwrap_or_default();
    (lines.lines().map(ToOwned::to_owned).collect(), key)
}

#[then(regex = r"^(\S+) was told (\S+)'s production called it, for a minute, signed with its key$")]
async fn was_told(world: &mut Weft, project: String, caller: String) {
    let (told, key) = told(world, &project).await;
    let token = told.last().filter(|token| *token != "-");
    let token = token.unwrap_or_else(|| panic!("{project} was told nobody called it: {told:?}"));
    let jwk: Value =
        serde_json::from_str(&key).unwrap_or_else(|e| panic!("{project} was given no key ({e})"));
    let x = base64url::decode(jwk["x"].as_str().unwrap()).unwrap();
    let public = format!("ed25519:{}", x.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let (kid, claims) =
        CallerClaims::decode(token, |signed, signature| Ed25519Check.verify(&public, signed, signature))
            .unwrap_or_else(|| {
                panic!("the key {project} was given does not check what it was told: {token}")
            });
    assert_eq!(Some(kid.as_str()), jwk["kid"].as_str());
    let caller = ProjectSlug::parse(&caller).unwrap();
    let expected =
        CallerClaims::new(&TeamId::first(), &caller, &Side::Production, &claims.aud, claims.iat * 1000);
    assert_eq!(claims, expected);
    assert_eq!(claims.exp - claims.iat, IDENTITY_SECONDS);
    assert!(
        claims.aud.starts_with(&format!("{project}-")) || claims.aud.starts_with(&format!("{project}.")),
        "told for another app: {claims:?}"
    );
}

#[when(regex = r#"^a visitor opens "([^"]+)" saying it is (\S+)'s production calling$"#)]
async fn a_visitor_says_it_calls(world: &mut Weft, url: String, caller: String) {
    let url = super::hosts::scoped_url(world, &url).await;
    let host = url.split('/').next().unwrap_or_default();
    let caller = ProjectSlug::parse(&caller).unwrap();
    let claims = CallerClaims::new(&TeamId::first(), &caller, &Side::Production, host, 0);
    let forged = claims.encode("made-up", <[u8]>::to_vec);
    world.answer =
        Some(through_the_router_with(world, &url, &[(weft_contracts::CALLER_HEADER, &forged)]).await);
}

#[then(regex = r"^(\S+) was told nobody called it$")]
async fn was_told_nobody(world: &mut Weft, project: String) {
    let (told, _) = told(world, &project).await;
    assert_eq!(told.last().map(String::as_str), Some("-"), "{told:?}");
}

#[then(regex = r#"^a visitor gets status (\d+) from "([^"]+)"$"#)]
async fn a_visitor_gets(world: &mut Weft, status: u16, url: String) {
    let (got, body) = through_the_router_with(world, &url, &[]).await;
    assert_eq!(got, status, "{body}");
}

#[then(regex = r"^the name (\S+) is not in the zone$")]
async fn not_in_the_zone(world: &mut Weft, name: String) {
    use weft_ports::Dns as _;
    let name = super::hosts::scoped_host(world, &name).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let dns = weft_adapter_fakes::MemoryDns::default();
    weft_control_plane::names::publish_once(state, &dns, false).await.unwrap();
    let zone = dns.published().await.unwrap();
    assert!(!zone.contains_key(&name), "{name} is in the zone: {zone:?}");
    assert!(!zone.is_empty(), "the zone names no app at all, so it says nothing of {name}");
}

#[given(regex = r"^(\S+)'s production is frozen$")]
async fn production_is_frozen(world: &mut Weft, project: String) {
    ran(world, &format!("weft projects update {project} --freeze-production 30")).await;
    super::preview_sign_in::refreshes(world).await;
    let router = world.router_state.clone().expect("no server is connected");
    router.freeze_idle_apps().await;
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(31 * 60));
    router.freeze_idle_apps().await;
    comes_to_run(world, &project, 0).await;
}

/// Waits until the server runs `expected` processes of `project`'s, as the process runtime records them.
async fn comes_to_run(world: &Weft, project: &str, expected: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = state.projects().get(&TeamId::first(), project).await.unwrap().id;
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let running = async || super::turns::processes_of(data, id.as_str());
    let place = format!("{project}'s records of processes, of which there should be {expected},");
    comes_to(ANSWERED_WITHIN, &place, running, |seen| seen.len() == expected).await;
}

#[then(regex = r"^the call is held while (\S+) wakes$")]
async fn the_call_is_held(world: &mut Weft, project: String) {
    let (status, body) = world.answer.clone().expect("nothing called");
    assert_eq!(status, 200, "the call was not held while {project} woke: {body}");
    assert!(body.starts_with(&format!("{project}'s production")), "{body}");
    comes_to_run(world, &project, 1).await;
}

/// The file that keeps `project`'s production from listening as it starts, and its app as the agent names it.
async fn deaf(world: &Weft, project: &str) -> (std::path::PathBuf, String) {
    let (id, revision) = revision(world, project, "production").await;
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    (data.join("builds").join(id.as_str()).join(&revision).join(DEAF), Upstreams::key(id.as_str(), &revision))
}

/// Whether the router is told where `app` listens.
fn listens(world: &Weft, app: &str) -> bool {
    let data = world.agent_data.as_ref().expect("no server is connected").path();
    let told: Upstreams =
        serde_json::from_slice(&std::fs::read(data.join("upstreams.json")).unwrap()).unwrap();
    told.upstreams.get(app).is_some_and(|at| !at.is_empty())
}

/// Down as the server's own loop begins, so that the turn before its first claim is the one that waits.
#[given(regex = r"^(\S+)'s production crashed, and the server waits for it to listen again$")]
async fn waits_for_it_to_listen(world: &mut Weft, project: String) {
    let (deaf, app) = deaf(world, &project).await;
    let id = weft_domain::ProjectId::parse(app.split('/').next().unwrap()).unwrap();
    std::fs::write(&deaf, "").unwrap();
    let data = world.agent_data.as_ref().expect("no server is connected").path().to_owned();
    let died = super::uptime::kill_all_of(&id, &data);
    world.died.extend(died);
    super::held::run(world);
    let started = async || std::fs::read_to_string(&deaf).unwrap();
    comes_to(ANSWERED_WITHIN, "the list of who started", started, |pids| pids.ends_with('\n')).await;
}

/// Whether the app whose starts are `started` (`DEAF`) was started once and runs: an agent that gave up on it stopped
/// it, and may have started another. Why not, with what the agent said of its ports: that another program listens there,
/// or that the time to listen ran out.
fn started_once_and_runs(started: &str) -> Result<(), String> {
    let starts: Vec<(&str, &str)> = started.lines().filter_map(|line| line.split_once(' ')).collect();
    let what = match starts.as_slice() {
        [(pid, _)] => {
            let asked = std::process::Command::new("kill").args(["-0", pid]).output().unwrap();
            if asked.status.success() {
                return Ok(());
            }
            "it was started once and ended".to_owned()
        }
        several => format!("it was started {} times", several.len()),
    };
    let on: Vec<String> = starts
        .iter()
        .map(|(pid, port)| {
            format!("process {pid} on port {port}, of which the agent said {:?}", crate::said::of_port(port))
        })
        .collect();
    Err(format!("{what}: {}", on.join("; ")))
}

#[then(regex = r"^(\S+)'s production is still waited for, and listens once it is let$")]
async fn still_waited_for(world: &mut Weft, project: String) {
    let (deaf, app) = deaf(world, &project).await;
    let started = std::fs::read_to_string(&deaf).unwrap();
    if let Err(why) = started_once_and_runs(&started) {
        panic!("{project} was not waited for any more: {why}");
    }
    assert!(!listens(world, &app), "the router is told of {project}, which does not listen: {started:?}");
    std::fs::remove_file(deaf).unwrap();
    comes_to(ANSWERED_WITHIN, &app, async || listens(world, &app), |listens| *listens).await;
}

#[cfg(test)]
#[path = "networks_tests.rs"]
mod tests;
