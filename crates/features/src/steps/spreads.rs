//! `spreads.feature`: a busy production spread across the team's real servers (decision 0178), each its agent and its
//! router at an address of its own on the loopback (`pool.rs`), every router serving HTTPS and taking the channel from
//! the team's others on the one port they share, so a spread's router sends on for real what it cannot serve yet. The
//! team has no bucket, so a spread's server builds the production again from its commit.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use cucumber::{given, then, when};
use weft_contracts::{HostRoute, RouteEnvironment, RoutingTable};
use weft_domain::{
    Awake, EnvTarget, MemoryFigure, ProjectId, ServerApps, ServerId, Spread, SpreadPhase, TeamId, Timestamp,
};
use weft_ports::{Clock as _, ProjectStore, ServerStore, Settings, SpreadStore};

use super::builds::{answer_from, ask};
use super::comes_to::{Look, all_come, missing};
use super::held::answered_words;
use super::moves::{ANSWER, SHOP, deploy_shop};
use super::places::channel_at;
use super::pool::{WITHIN, join_at, pool, runs_a_process_of, server};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// A server whose agent takes spreads joins the pool at the next address on the loopback, saying its processors.
pub(super) async fn joins(world: &mut Weft, id: &str, memory_mb: u64, cpus: u32) {
    super::autoscaling_load::enough_minutes_have_been(world);
    let count = world.pool.as_ref().map_or(0, |p| p.servers.len());
    let address = IpAddr::V4(Ipv4Addr::new(127, 0, 0, u8::try_from(count + 1).unwrap()));
    world.processors.retain(|(server, _)| server != id);
    world.processors.push((id.to_owned(), cpus));
    let channel = channel_at(world, address);
    join_at(world, id, memory_mb, address, Some(channel)).await;
}

#[given(regex = r"^(srv_\d+) with (\d+) MB and (\d+) processors runs shop's production, taking spreads$")]
async fn runs_shop_taking_spreads(world: &mut Weft, id: String, memory_mb: u64, cpus: u32) {
    joins(world, &id, memory_mb, cpus).await;
    deploy_shop(world, &id).await;
}

#[given(regex = r"^(srv_\d+) with (\d+) MB and (\d+) processors is connected, taking spreads$")]
async fn connected_taking_spreads(world: &mut Weft, id: String, memory_mb: u64, cpus: u32) {
    joins(world, &id, memory_mb, cpus).await;
}

/// An agent from before spreads, played through the agent API: its hello says nothing of them.
#[given(regex = r"^(srv_\d+) with (\d+) MB and (\d+) processors is connected$")]
async fn connected_from_before(world: &mut Weft, id: String, memory_mb: u64, cpus: u32) {
    super::autoscaling_load::calls_in(world, &id, memory_mb, cpus).await;
}

pub(super) async fn shop(world: &Weft) -> ProjectId {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    state.projects().get(&TeamId::first(), "shop").await.unwrap().id
}

pub(super) async fn spread_to(world: &Weft, to: &str) {
    spread(world, shop(world).await, ServerId::parse(to).unwrap()).await;
}

/// `project`'s production spread to `server` as the autoscaler spreads a busy server's, by the store's
/// compare-and-set, and made known to the team's held claims as it makes one known.
pub(super) async fn spread(world: &Weft, project: ProjectId, server: ServerId) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let now = state.clock.now();
    let spread = Spread {
        team: TeamId::first(),
        project,
        server,
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: now,
        left_at: None,
    };
    let made = state.servers.spread(spread, weft_domain::failover::cutoff(now)).await.unwrap();
    assert!(made, "the store refused the spread");
    state.changes.announce(Some(&TeamId::first())).await;
}

#[given(regex = r"^shop's production spreads to (srv_\d+)$")]
async fn spreads_to(world: &mut Weft, to: String) {
    spread_to(world, &to).await;
    let home = home(world).await;
    eventually_served(world, &home, &[to.as_str()]).await;
}

/// A server played through the agent API, so its agent stays one from before what a real one here takes.
#[given(regex = r"^shop's production is spread to (srv_\d+), which calls in and does nothing else$")]
async fn is_spread_to_a_played_one(world: &mut Weft, to: String) {
    spread_to(world, &to).await;
}

/// The spread's server cannot fetch the repository, so it builds nothing and runs nothing of shop's, while its
/// router's table names shop's production with its home running it.
#[given(regex = r"^shop's production spreads to (srv_\d+), which has not started it yet$")]
async fn spreads_unstarted(world: &mut Weft, to: String) {
    server(world, &to).reach.store(false, Ordering::SeqCst);
    spread_to(world, &to).await;
    let home = home(world).await;
    let table = async |id: &str| route(world, id).await;
    tables_name_each_other(&home, &to, table).await.unwrap_or_else(|why| panic!("{why}"));
    assert!(!runs_a_process_of(world, &to, shop(world).await.as_str()), "{to} started shop");
}

/// Waits until `table` gives a route for shop at `to` that names `home` running it, and one at `home` that names `to`.
async fn tables_name_each_other(
    home: &str,
    to: &str,
    table: impl AsyncFn(&str) -> Option<HostRoute>,
) -> Result<(), String> {
    let look = async || {
        let named = table(to).await.is_some_and(|r| {
            r.spread_from.as_deref() == Some(home)
                && r.servers.iter().any(|s| s.id == home && s.runs(&r.revision))
        });
        // The home believes a visitor the spread sends on only once its own table names the spread (decision 0178).
        let believed = table(home).await.is_some_and(|r| r.servers.iter().any(|s| s.id == to));
        let tables = [(named, to, home), (believed, home, to)].into_iter().filter(|(names, ..)| !names);
        let said = |id, other| format!("{id}'s table never named {other} for shop");
        missing(tables.map(|(_, id, other)| (id.to_owned(), said(id, other))).collect())
    };
    all_come(WITHIN, look).await
}

/// `id`'s router asks its test authority for the certificates its table needs, until its agent was answered that it has `host`'s.
#[given(regex = r"^(srv_\d+) gets a certificate for (\S+)$")]
#[when(regex = r"^(srv_\d+) gets a certificate for (\S+)$")]
async fn gets_a_certificate(world: &mut Weft, id: String, host: String) {
    let router = Arc::clone(&server(world, &id).router);
    let has = |word: &ServerApps| word.tls.iter().any(|s| s.host() == host && s.until().is_some());
    let what = format!("has a certificate for {host}");
    let said = says(world, (&id, &what), async || router.issue_certificates().await, has).await;
    said.unwrap_or_else(|why| panic!("{why}"));
}

#[when(regex = r"^shop's production spreads to (srv_\d+), which runs it and has no certificate for it yet$")]
async fn spreads_uncertified(world: &mut Weft, to: String) {
    spread_to(world, &to).await;
    let project = shop(world).await;
    says_it_runs(world, &to, &project).await.unwrap_or_else(|why| panic!("{why}"));
    assert!(runs_a_process_of(world, &to, project.as_str()), "{to} runs no process of shop's");
}

async fn says_it_runs(world: &Weft, id: &str, project: &ProjectId) -> Result<(), String> {
    let runs = |w: &ServerApps| w.apps.iter().any(|a| a.project == *project && a.awake == Awake::Running);
    says(world, (id, "runs shop"), async || (), runs).await
}

/// Waits until the control plane has answered a word of `id`'s that `holds`, saying that it `what`, and `asks` before each look.
async fn says(
    world: &Weft,
    (id, what): (&str, &str),
    mut asks: impl AsyncFnMut(),
    holds: impl Fn(&ServerApps) -> bool,
) -> Result<(), String> {
    let look = async || {
        asks().await;
        let words = answered_words(world, Timestamp::from_millis(0)).await;
        let said = words.iter().any(|word| word.server.as_str() == id && holds(word));
        let never = format!("the control plane never answered a word of {id}'s that it {what}");
        missing(if said { Vec::new() } else { vec![(id.to_owned(), never)] })
    };
    all_come(WITHIN, look).await
}

/// Where Weft's names lead, by the servers' addresses.
async fn led_to(world: &Weft) -> Vec<String> {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let dns = weft_adapter_fakes::MemoryDns::default();
    // The servers are on the loopback, which only a private zone may name.
    weft_control_plane::names::publish_once(state, &dns, true).await.unwrap();
    let addresses = dns.addresses(&super::hosts::scoped_host(world, SHOP).await);
    let servers = pool(world).servers.iter().filter(|server| addresses.contains(&server.address));
    servers.map(|server| server.id.clone()).collect()
}

#[then(regex = r"^shop's visitors are sent to (srv_\d+) alone$")]
async fn visitors_sent_to_one(world: &mut Weft, id: String) {
    assert_eq!(led_to(world).await, [id]);
}

#[then(regex = r"^shop's visitors are sent to (srv_\d+) and (srv_\d+)$")]
async fn visitors_sent_to_both(world: &mut Weft, home: String, spread: String) {
    assert_eq!(led_to(world).await, [home, spread]);
}

#[when(regex = r"^a visitor asks (srv_\d+)'s router for shop$")]
async fn a_visitor_asks(world: &mut Weft, id: String) {
    let visitor = SocketAddr::from(([203, 0, 113, 9], 50_000));
    let router = Arc::clone(&server(world, &id).router);
    let host = super::hosts::scoped_host(world, SHOP).await;
    let (status, _, body) = answer_from(router, Some(visitor), ("GET", ""), &format!("{host}/"), &[]).await;
    let answered = Arc::clone(&pool(world).answered);
    answered.lock().unwrap().push((status, body));
}

#[then(regex = r#"^(srv_\d+) answers the visitor "([^"]+)", while (srv_\d+) runs no process of shop's$"#)]
async fn answered_by(world: &mut Weft, by: String, text: String, idle: String) {
    let last = pool(world).answered.lock().unwrap().last().cloned();
    assert_eq!(last, Some((200, text)), "what the visitor was answered");
    let project = shop(world).await;
    assert!(runs_a_process_of(world, &by, project.as_str()), "{by} runs no process of shop's");
    assert!(!runs_a_process_of(world, &idle, project.as_str()), "{idle} runs shop");
}

/// The server shop's production is placed on: its home.
async fn home(world: &Weft) -> String {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = shop(world).await;
    let placements = state.servers.placements().await.unwrap();
    let home = placements.iter().find(|p| p.project == project && p.environment == EnvTarget::Production);
    home.map(|p| p.server.to_string()).expect("shop's production is placed nowhere")
}

/// Whether shop's production is placed on `home` and spread to `spreads` alone, each serving or leaving, and each of
/// those servers runs a process of it and answers for it.
async fn served(world: &Weft, home: &str, spreads: &[&str]) -> Look {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let (project, public) = (shop.id, !shop.access.private);
    let placed = self::home(world).await;
    let all = state.servers.spreads_of(std::slice::from_ref(&project)).await.unwrap();
    let running: Vec<(String, SpreadPhase)> =
        all.iter().filter(|s| s.phase.runs()).map(|s| (s.server.to_string(), s.phase)).collect();
    let answers = async |id: &str| {
        if !runs_a_process_of(world, id, project.as_str()) {
            return Err(format!("{id} runs no process of shop's"));
        }
        // A private project has no public name for a router to serve (decision 0167).
        let host = super::hosts::scoped_host(world, SHOP).await;
        let answer = ask(Arc::clone(&server(world, id).router), &format!("{host}/"), &[]).await;
        if public && answer != (200, ANSWER.to_owned()) {
            return Err(format!("{id}'s router answered {answer:?}"));
        }
        Ok(())
    };
    let others = pool(world).servers.iter().map(|s| s.id.as_str()).filter(|id| *id != home);
    let strays: Vec<&str> =
        others.filter(|id| !spreads.contains(id) && runs_a_process_of(world, id, project.as_str())).collect();
    served_as((home, spreads), (&placed, &running), &strays, answers).await
}

/// `served` by what was seen: where production is `placed`, the spreads that run it, and the `strays` that still have a
/// process of it. A server is asked for its answer only once those before it are right.
async fn served_as(
    (home, spreads): (&str, &[&str]),
    (placed, running): (&str, &[(String, SpreadPhase)]),
    strays: &[&str],
    answers: impl AsyncFn(&str) -> Result<(), String>,
) -> Look {
    let by_all = || std::iter::once(home).chain(spreads.iter().copied());
    let mut still = BTreeSet::from(["the home".to_owned(), "no other spread".to_owned()]);
    still.extend(spreads.iter().map(|id| format!("{id} serves")));
    still.extend(by_all().map(|id| format!("{id} answers")));
    still.extend(strays.iter().map(|id| format!("{id} stops")));
    if placed != home {
        return Err((still, format!("shop's production is placed on {placed}")));
    }
    still.remove("the home");
    for (on, phase) in running {
        if matches!(phase, SpreadPhase::Serving | SpreadPhase::Leaving) {
            still.remove(&format!("{on} serves"));
        }
    }
    if running.iter().all(|(on, _)| spreads.contains(&on.as_str())) {
        still.remove("no other spread");
    }
    if still.contains("no other spread") || spreads.iter().any(|id| still.contains(&format!("{id} serves"))) {
        return Err((still, format!("shop's production runs as spreads on {running:?}")));
    }
    for id in by_all() {
        if let Err(why) = answers(id).await {
            return Err((still, why));
        }
        still.remove(&format!("{id} answers"));
    }
    if strays.is_empty() { Ok(()) } else { Err((still, format!("{strays:?} still run a process of shop's"))) }
}

async fn eventually_served(world: &Weft, home: &str, spreads: &[&str]) {
    if let Err(why) = all_come(WITHIN, async || served(world, home, spreads).await).await {
        let activity = weft_activity(world).await;
        panic!("{why}; the activity log says:\n{activity}");
    }
}

async fn weft_activity(world: &Weft) -> String {
    weft(world, "weft activity", TOKEN).await.stdout
}

#[then(regex = r"^shop's production is served by (srv_\d+) and (srv_\d+)$")]
async fn served_by_both(world: &mut Weft, home: String, spread: String) {
    eventually_served(world, &home, &[spread.as_str()]).await;
}

#[then(regex = r"^shop's production is served by (srv_\d+) alone$")]
async fn served_alone(world: &mut Weft, home: String) {
    eventually_served(world, &home, &[]).await;
}

/// shop's production route in the routing table `id`'s agent last wrote for its router.
pub(super) async fn route(world: &Weft, id: &str) -> Option<HostRoute> {
    let project = shop(world).await;
    let text = std::fs::read(server(world, id).data.path().join("routes.json")).ok()?;
    let table: RoutingTable = serde_json::from_slice(&text).ok()?;
    table
        .every_route()
        .find(|r| r.project == project.as_str() && r.environment == RouteEnvironment::Production)
        .cloned()
}

#[then(regex = r"^(srv_\d+)'s routing table says it runs shop's production as a spread from (srv_\d+)$")]
async fn table_says_spread_from(world: &mut Weft, id: String, home: String) {
    let found = route(world, &id).await.expect("its table has no route for shop's production");
    assert_eq!(found.spread_from.as_deref(), Some(home.as_str()), "{found:?}");
    assert!(found.servers.iter().any(|s| s.id == home && s.runs(&found.revision)), "{found:?}");
}

#[then(regex = r"^(srv_\d+)'s routing table says shop's production also runs on (srv_\d+)$")]
async fn table_says_also_runs(world: &mut Weft, id: String, spread: String) {
    let found = route(world, &id).await.expect("its table has no route for shop's production");
    assert_eq!(found.spread_from, None, "{id} is shop's home: {found:?}");
    assert!(found.servers.iter().any(|s| s.id == spread && s.runs(&found.revision)), "{found:?}");
}

#[then(regex = r#"^`weft servers list` says "([^"]+)" under (srv_\d+)$"#)]
async fn the_list_says_under(world: &mut Weft, text: String, id: String) {
    let lines = super::moves::under(world, &id).await;
    // Each line names an app, then what runs of it and how much room is left, each after a semicolon.
    let named = lines.iter().any(|line| line.split("; ").next() == Some(text.as_str()));
    assert!(named, "under {id}: {lines:?}");
}

#[given(regex = r"^`weft servers list` says that (srv_\d+) and (srv_\d+) each set (\d+ of \d+) MB aside$")]
#[then(regex = r"^`weft servers list` says that (srv_\d+) and (srv_\d+) each set (\d+ of \d+) MB aside$")]
async fn the_list_says_set_aside(world: &mut Weft, home: String, spread: String, aside: String) {
    let memory = format!("  {} MB", aside.replace(" of ", "/"));
    let outcome = weft(world, "weft servers list", TOKEN).await;
    for id in [home, spread] {
        let line = outcome.stdout.lines().find(|line| line.starts_with(&format!("{id} ")));
        assert!(line.is_some_and(|line| line.contains(&memory)), "{id}: {}", outcome.stdout);
    }
}

/// Put into the store: no command or page sets it yet.
#[given(regex = r"^shop's production is to have (\d+) MB from its next deploy on$")]
async fn is_to_have(world: &mut Weft, memory_mb: String) {
    let production = MemoryFigure::parse(&memory_mb).unwrap();
    let project = shop(world).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let mut sets = |settings: &mut Settings| {
        settings.memory.production = production;
        true
    };
    assert!(state.projects.change_settings(&project, &mut sets).await.unwrap().is_some());
}

#[then(regex = r"^`weft servers list` says nothing of shop under (srv_\d+)$")]
async fn the_list_says_nothing_under(world: &mut Weft, id: String) {
    let lines = super::moves::under(world, &id).await;
    assert!(!lines.iter().any(|line| line.contains("shop")), "under {id}: {lines:?}");
}

#[then(regex = r"^`weft deployments list shop` says its production is running on (.+)$")]
async fn deployments_say_running_on(world: &mut Weft, servers: String) {
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.stdout.contains(&format!("running on {servers}")), "{}", outcome.stdout);
}

#[then("`weft activity` says nothing of spreading")]
async fn activity_says_nothing_of_spreading(world: &mut Weft) {
    let outcome = weft(world, "weft activity", TOKEN).await;
    assert!(!outcome.stdout.contains("spread"), "{}", outcome.stdout);
}

/// One pass of Weft's names, as its loop makes one, into a zone in memory.
#[when("Weft publishes its names")]
async fn publishes_its_names(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let dns = weft_adapter_fakes::MemoryDns::default();
    weft_control_plane::names::publish_once(state, &dns, false).await.unwrap();
}

/// One turn of the moves loop, as its timer takes one, and what changed made known to the team's held claims.
#[when("Weft takes its moves a step")]
async fn takes_its_moves_a_step(world: &mut Weft) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    for (_, turn) in weft_control_plane::moving::step_every_team(&state).await {
        turn.expect("the moves loop could not take its turn");
    }
    state.changes.announce(Some(&TeamId::first())).await;
}

#[cfg(test)]
#[path = "spreads_tests.rs"]
mod tests;
