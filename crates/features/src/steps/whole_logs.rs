//! `whole-logs.feature` (decision 0085) and `full-metrics.feature` (decision 0099): `weft logs --whole`,
//! `weft metrics --full` and their links, read from the scenario's own router as if each link's host were that
//! router's address.

use std::io::{Cursor, Read};

use cucumber::{given, then, when};
use weft_contracts::RouterLinks;

use super::https::ANSWERED_WITHIN;
use super::projects::weft;
use super::time_that_ran::answered;
use crate::world::{TOKEN, Weft};

/// Reads `url` from the router at `router` (`127.0.0.1:<port>`), its host sent as `host`, or the link's own: its
/// status and body.
fn get(router: &str, url: &str, host: Option<&str>) -> Result<(u16, Box<dyn Read + Send>), String> {
    let rest = url.strip_prefix("https://").ok_or_else(|| format!("not a link a router answers: {url}"))?;
    let (named, path) = rest.split_once('/').unwrap_or((rest, ""));
    let http: ureq::Agent =
        ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).build().into();
    let request = http.get(format!("http://{router}/{path}")).header("host", host.unwrap_or(named));
    let (status, body) = answered(ANSWERED_WITHIN, move || {
        let response = request.call()?;
        let (status, mut body) = (response.status().as_u16(), Vec::new());
        response.into_body().into_reader().read_to_end(&mut body)?;
        Ok((status, body))
    })?;
    Ok((status, Box::new(Cursor::new(body))))
}

/// What the CLI reads a router's link with in a scenario: the scenario's router, whatever host the link names.
pub(crate) fn opener(router: Option<String>) -> impl Fn(&str) -> Result<Box<dyn Read + Send>, String> {
    move |url: &str| {
        let router = router.as_deref().ok_or("no router is running in this scenario")?;
        match get(router, url, None)? {
            (200, body) => Ok(body),
            (status, _) => Err(format!("its router answered {status}")),
        }
    }
}

fn status(world: &Weft, url: &str, host: Option<&str>) -> u16 {
    let router = world.router.as_deref().expect("no router is running");
    get(router, url, host).unwrap().0
}

fn link(world: &Weft) -> &str {
    world.router_link.as_deref().expect("no link to what a server keeps yet")
}

/// The one link `command` prints with `--json`.
async fn only_link(world: &mut Weft, command: &str) -> String {
    let outcome = weft(world, command, TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let links: RouterLinks = serde_json::from_str(&outcome.stdout).unwrap();
    let [only] = links.links.as_slice() else { panic!("one link, one server: {links:?}") };
    only.url.clone()
}

#[given("I have the link to shop's whole log")]
async fn the_link(world: &mut Weft) {
    world.router_link = Some(only_link(world, "weft --json logs shop --whole").await);
}

#[given("I have the link to shop's full metrics")]
async fn the_metrics_link(world: &mut Weft) {
    world.router_link = Some(only_link(world, "weft --json metrics shop --full").await);
}

#[then(expr = "the link with a whole log's grant for its grant gets status {int}")]
async fn a_log_grant_for_a_grant_gets(world: &mut Weft, expected: u16) {
    let log = only_link(world, "weft --json logs shop --whole").await;
    let (_, grant) = log.split_once("grant=").unwrap();
    let (start, _) = link(world).split_once("grant=").unwrap();
    assert_eq!(status(world, &format!("{start}grant={grant}"), None), expected);
}

#[when("the router on that server writes what it counted")]
fn the_router_writes(world: &mut Weft) {
    let state = world.router_state.clone().expect("no server is connected");
    state.report_load(0).unwrap();
}

#[then(expr = "the link gets status {int}")]
fn the_link_gets(world: &mut Weft, expected: u16) {
    assert_eq!(status(world, link(world), None), expected);
}

#[then(expr = "the link asked on {string} gets status {int}")]
async fn the_link_on_another_host_gets(world: &mut Weft, host: String, expected: u16) {
    let host = super::hosts::scoped_host(world, &host).await;
    assert_eq!(status(world, link(world), Some(&host)), expected);
}

#[then(expr = "the link with its grant changed gets status {int}")]
fn the_changed_link_gets(world: &mut Weft, expected: u16) {
    let url = link(world);
    let (start, grant) = url.split_once("grant=").unwrap();
    // A digit of the grant's JSON, hex-encoded, turned into another: still hex, no longer what was signed.
    let (at, digit) = grant.char_indices().nth(20).unwrap();
    let changed =
        format!("{start}grant={}{}{}", &grant[..at], if digit == '0' { '1' } else { '0' }, &grant[at + 1..]);
    assert_eq!(status(world, &changed, None), expected);
}

#[then(expr = "a link with a share link for its grant gets status {int}")]
async fn a_share_link_for_a_grant_gets(world: &mut Weft, expected: u16) {
    let outcome = weft(world, "weft --json share shop", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let shared: serde_json::Value = serde_json::from_str(&outcome.stdout).unwrap();
    let token = shared["url"].as_str().and_then(|url| url.split_once("link=")).unwrap().1.to_owned();
    let (start, _) = link(world).split_once("grant=").unwrap();
    assert_eq!(status(world, &format!("{start}grant={token}"), None), expected);
}
