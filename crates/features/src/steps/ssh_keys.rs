//! `ssh-keys.feature`: `weft servers rotate-key`, `revoke-key` and `install --password` against the real control
//! plane, with the server and its `authorized_keys` in memory (decision 0070).

use cucumber::{given, then, when};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_contracts::ServerConnected;
use weft_domain::{ServerId, TeamId};
use weft_ports::ServerStore;

use super::install::{UBUNTU, add_server, printed_key};
use super::projects::{weft, weft_piped};
use crate::world::{Outcome, TOKEN, Weft};

/// deploy's own key, which nothing Weft does may touch.
const OWN: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIDeployOwnKey deploy@laptop";
/// deploy's password on the server, which Weft uses once and keeps nowhere.
const PASSWORD: &str = "correct horse battery staple";

/// The lines of deploy's `authorized_keys` on `host` that are Weft's.
fn wefts(world: &Weft, host: &str) -> Vec<String> {
    let lines = world.ssh.as_ref().expect("the control plane is not running").authorized(host, "deploy");
    lines.into_iter().filter(|line| line.split(' ').nth(2).is_some_and(|c| c.starts_with("weft@"))).collect()
}

/// The public key Weft holds for `server` now, if any.
async fn held(world: &Weft, server: &str) -> Option<String> {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = ServerId::parse(server).unwrap();
    let connection = state.servers.connection(&TeamId::first(), &id).await.unwrap().expect("no such server");
    connection.key.map(|key| key.public_key)
}

#[given(regex = r"^deploy has a key of their own on the server at (\S+)$")]
fn own_key(world: &mut Weft, host: String) {
    world.ssh.as_ref().unwrap().authorize(&host, "deploy", OWN);
}

/// `keep_key: false`, which the CLI has no flag for. The key made is the one a `weft servers connect` would print.
#[given(regex = r"^a program connected (\S+) as deploy, saying that Weft need not keep its key$")]
async fn connected_not_kept(world: &mut Weft, host: String) {
    let state = *world.control_plane.clone().expect("the control plane is not running");
    let asked = serde_json::json!({"host": host, "user": "deploy", "keep_key": false});
    let request = axum::http::Request::post("/v1/servers")
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("content-type", "application/json")
        .body(axum::body::Body::from(asked.to_string()))
        .unwrap();
    let response = weft_control_plane::router(state).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&body));
    let made: ServerConnected = serde_json::from_slice(&body).unwrap();
    let outcome = Outcome { code: 0, stdout: made.public_key, stderr: String::new() };
    world.history.push((format!("servers connect {host}"), outcome));
}

#[given(regex = r"^the server at (\S+) no longer lets in Weft's key$")]
fn no_longer(world: &mut Weft, host: String) {
    for line in wefts(world, &host) {
        world.ssh.as_ref().unwrap().unauthorize(&host, "deploy", &line);
    }
}

#[given(regex = r"^the server at (\S+) runs Ubuntu 24\.04 and lets deploy in with a password$")]
fn with_password(world: &mut Weft, host: String) {
    add_server(world, &host, UBUNTU, "root");
    world.ssh.as_ref().unwrap().set_password(&host, "deploy", PASSWORD);
}

#[when(regex = r"^I run `(.+)` with the password piped in$")]
async fn run_with_password(world: &mut Weft, command: String) {
    let outcome = weft_piped(world, &command, TOKEN, &[], &format!("{PASSWORD}\n")).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

#[when(regex = r#"^I run `(.+)` with "([^"]*)" piped in$"#)]
async fn run_with_piped(world: &mut Weft, command: String, piped: String) {
    let outcome = weft_piped(world, &command, TOKEN, &[], &format!("{piped}\n")).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

#[then(regex = r"^the server at (\S+) lets in Weft's new key for (srv_\S+) and no other of Weft's$")]
async fn lets_in_the_new_key(world: &mut Weft, host: String, server: String) {
    let held = held(world, &server).await.expect("Weft holds no key");
    assert_ne!(held, printed_key(world), "the key was not replaced");
    assert!(held.ends_with(&format!(" weft@{server}")), "{held}");
    assert_eq!(wefts(world, &host), [held]);
}

#[then(regex = r"^the server at (\S+) lets in Weft's key for (srv_\S+)$")]
async fn lets_in_the_key(world: &mut Weft, host: String, server: String) {
    let held = held(world, &server).await.expect("Weft holds no key");
    assert_eq!(held, printed_key(world));
    assert_eq!(wefts(world, &host), [held]);
}

#[then(regex = r"^the server at (\S+) lets in no key of Weft's$")]
fn lets_in_none(world: &mut Weft, host: String) {
    assert_eq!(wefts(world, &host), Vec::<String>::new());
}

#[then(regex = r"^the server at (\S+) still lets in deploy's own key$")]
fn keeps_own(world: &mut Weft, host: String) {
    assert!(world.ssh.as_ref().unwrap().authorized(&host, "deploy").contains(&OWN.to_owned()));
}

#[then(expr = "Weft still holds the key it made for {word}")]
async fn still_holds(world: &mut Weft, server: String) {
    assert_eq!(held(world, &server).await, Some(printed_key(world)));
}

#[then(regex = r"^`weft servers list` shows (srv_\S+) with no SSH key$")]
async fn listed_without_key(world: &mut Weft, server: String) {
    let outcome = weft(world, "weft servers list", TOKEN).await;
    let mut lines = outcome.stdout.lines().skip_while(|line| !line.starts_with(&format!("{server} ")));
    let (row, under) = (lines.next().expect(&outcome.stdout), lines.next().unwrap_or_default());
    assert!(under.starts_with("    ") && under.contains("no SSH key"), "{row}\n{under}");
    assert_eq!(held(world, &server).await, None);
}

/// Every answer and log line Weft gave, every command it ran on the server, and its listing of servers.
#[then("nothing Weft shows holds the password")]
async fn password_kept_nowhere(world: &mut Weft) {
    let listed = weft(world, "weft servers list --json", TOKEN).await;
    let activity = weft(world, "weft activity --json", TOKEN).await;
    let mut shown: Vec<String> = [listed, activity].into_iter().flat_map(|o| [o.stdout, o.stderr]).collect();
    shown.extend(world.history.iter().flat_map(|(_, o)| [o.stdout.clone(), o.stderr.clone()]));
    let ran = world.ssh.as_ref().unwrap().ran();
    shown.extend(ran.into_iter().flat_map(|r| [r.command, String::from_utf8_lossy(&r.stdin).into_owned()]));
    assert!(shown.iter().all(|said| !said.contains(PASSWORD) && !said.contains("battery staple")));
}

/// `ssh-sessions.feature`: the agent's token the install script carried, the one secret an install hands a server,
/// is in no entry of the activity log.
#[then("nothing the install script was handed is in the activity log")]
async fn install_handed_nothing_to_the_log(world: &mut Weft) {
    let ran = world.ssh.as_ref().expect("the control plane is not running").ran();
    let scripts: Vec<String> =
        ran.into_iter().map(|r| String::from_utf8_lossy(&r.stdin).into_owned()).collect();
    let tokens: Vec<&str> =
        scripts.iter().flat_map(|s| s.lines()).filter_map(|l| l.strip_prefix("WEFT_AGENT_TOKEN=")).collect();
    assert!(!tokens.is_empty(), "no install script handed the server a token");
    let activity = weft(world, "weft activity --json", TOKEN).await;
    assert!(activity.stdout.contains("began an SSH session"), "{}", activity.stdout);
    assert!(tokens.iter().all(|token| token.len() > 16 && !activity.stdout.contains(token)));
}
