//! `spreads.feature`'s deploys across a spread production's servers and a failover onto a spread (decision 0178): a new
//! revision goes live once its home runs it, a spread that cannot build it yet sends its visitors on to a server that
//! runs it until its own replicas of it are up and the revision before stops there; and a failed home's production stays
//! where its spread already serves it, which becomes its home.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cucumber::{given, then, when};

use super::builds::answer_from;
use super::moves::SHOP;
use super::networks::revision;
use super::pool::{WITHIN, server};
use super::projects::weft;
use super::spreads::route;
use crate::world::{TOKEN, Weft};

/// The revisions of `project` whose processes `id` runs, by the record its process runtime keeps of each one while it
/// runs (`<project>.<revision>.<process>.pid`).
fn revisions_running(world: &Weft, id: &str, project: &str) -> BTreeSet<String> {
    let run = server(world, id).data.path().join("run");
    let prefix = format!("{project}.");
    let Ok(entries) = std::fs::read_dir(run) else { return BTreeSet::new() };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".pid"))
        .filter_map(|name| {
            name.strip_prefix(&prefix).and_then(|rest| rest.split('.').next()).map(str::to_owned)
        })
        .collect()
}

/// What `id`'s router answers a visitor asking for shop, as one from outside.
pub(super) async fn asked(world: &Weft, id: &str) -> (u16, String) {
    let visitor = SocketAddr::from(([203, 0, 113, 9], 50_000));
    let router = Arc::clone(&server(world, id).router);
    let host = super::hosts::scoped_host(world, SHOP).await;
    let (status, _, body) = answer_from(router, Some(visitor), ("GET", ""), &format!("{host}/"), &[]).await;
    (status, body)
}

#[given(regex = r"^(srv_\d+) cannot fetch the repository$")]
fn cannot_fetch(world: &mut Weft, id: String) {
    server(world, &id).reach.store(false, Ordering::SeqCst);
}

#[when(regex = r"^(srv_\d+) can fetch the repository again$")]
fn can_fetch_again(world: &mut Weft, id: String) {
    server(world, &id).reach.store(true, Ordering::SeqCst);
}

#[then(regex = r#"^(srv_\d+) answers shop's visitors "([^"]+)" from shop's new revision$"#)]
async fn answers_from_the_new_revision(world: &mut Weft, id: String, text: String) {
    let deadline = Instant::now() + WITHIN;
    loop {
        let (project, live) = revision(world, "shop", "production").await;
        let answer = asked(world, &id).await;
        let runs = revisions_running(world, &id, project.as_str());
        if answer == (200, text.clone()) && runs.contains(&live) {
            return;
        }
        let why = format!(
            "{id}'s router answered {answer:?}; it runs {runs:?} of shop's, whose production is {live}"
        );
        assert!(Instant::now() < deadline, "{why}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[then(
    regex = r#"^(srv_\d+)'s router answers shop's visitors "([^"]+)", sent on while it runs none of shop's new revision$"#
)]
async fn sends_the_new_revision_on(world: &mut Weft, id: String, text: String) {
    let deadline = Instant::now() + WITHIN;
    loop {
        let (project, live) = revision(world, "shop", "production").await;
        let answer = asked(world, &id).await;
        let runs = revisions_running(world, &id, project.as_str());
        assert!(!runs.contains(&live), "{id} runs shop's new revision {live}, which it cannot have built");
        if answer == (200, text.clone()) {
            return;
        }
        let why = format!(
            "{id}'s router answered {answer:?}; it runs {runs:?} of shop's, whose production is {live}"
        );
        assert!(Instant::now() < deadline, "{why}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[then(regex = r"^the revision before stops on (srv_\d+)$")]
async fn the_revision_before_stops(world: &mut Weft, id: String) {
    let deadline = Instant::now() + WITHIN;
    loop {
        let (project, live) = revision(world, "shop", "production").await;
        let runs = revisions_running(world, &id, project.as_str());
        if runs == BTreeSet::from([live.clone()]) {
            return;
        }
        assert!(Instant::now() < deadline, "{id} runs {runs:?} of shop's, whose production is {live}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[then(regex = r"^(srv_\d+)'s routing table says it is shop's production's home$")]
async fn table_says_home(world: &mut Weft, id: String) {
    let deadline = Instant::now() + WITHIN;
    loop {
        let found = route(world, &id).await;
        if found.as_ref().is_some_and(|r| r.spread_from.is_none()) {
            return;
        }
        assert!(Instant::now() < deadline, "{id}'s table never named it shop's home: {found:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// What a deployment says of its servers follows what each last said it runs, a call or two behind.
#[then(regex = r#"^`weft deployments list shop` comes to say "([^"]+)"$"#)]
async fn the_list_comes_to_say(world: &mut Weft, text: String) {
    let deadline = Instant::now() + WITHIN;
    loop {
        let outcome = weft(world, "weft deployments list shop", TOKEN).await;
        if outcome.stdout.contains(&text) {
            return;
        }
        assert!(Instant::now() < deadline, "never said {text:?}:\n{}", outcome.stdout);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
