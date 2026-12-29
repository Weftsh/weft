//! Whom each server's table names and lists while the home of a spread production moves, as
//! `specs/tla/SpreadMoves.tla` has it: every server that may send it a visitor or a call by a table of one step before
//! or after.

use std::collections::BTreeMap;

use weft_contracts::RouteMove;
use weft_domain::network::{Network, NetworkName};
use weft_domain::{Awake, ServerApp, ServerApps, ServerTls};
use weft_ports::{AppStateStore, NetworkStore};

use super::super::super::super::routing_read::TeamReading;
use super::super::super::super::routing_table::table_of;
use super::*;

const SPEC: &str = include_str!("../../../../specs/tla/SpreadMoves.tla");

/// Every server of the team, by number: the edge's two; `FAR`, which shop left long ago and which forwards its custom
/// domain; `OLD` and `NEW`, which shop moves between; `SPREAD`; and `CALLER`, whose app calls shop in their network.
const TEAM: [u8; 7] = [1, 2, FAR, OLD, SPREAD, NEW, CALLER];
const FAR: u8 = 3;
const OLD: u8 = 4;
const SPREAD: u8 = 5;
const NEW: u8 = 6;
const CALLER: u8 = 7;

type Tables = BTreeMap<u8, RoutingTable>;

fn named(n: u8) -> String {
    format!("srv_x{n}")
}

/// shop as `TEAM` says, every server it runs on or moves to saying that it runs there.
async fn shop() -> Moving {
    let mut shop = Moving::of(EnvTarget::Production, Holder::Third).await;
    shop.books("mov_0", EnvTarget::Production).await;
    for (step, _) in LED_AT_THE_SWITCH {
        shop.takes_in("mov_0", step).await;
    }
    for n in [NEW, CALLER] {
        shop.plane.says(&shop.team, &id(&named(n)), &AgentReport { takes_spreads: true, ..says(n) }).await;
    }
    shop.from = std::mem::replace(&mut shop.to, (id(&named(NEW)), at(NEW)));
    shop.spread().await;
    let web = shop.plane.app(&shop.team, "web", &id(&named(CALLER))).await;
    let network = Network {
        projects: BTreeSet::from([web, shop.app.project.clone()]),
        ..Network::new(shop.team.clone(), NetworkName::parse("shop").unwrap())
    };
    shop.plane.state.networks.create(network).await.unwrap();
    for n in [OLD, NEW, SPREAD] {
        let app = ServerApp {
            project: shop.app.project.clone(),
            revision: "rev_shop".to_owned(),
            awake: Awake::Running,
            last_visit: None,
            freeze_after: None,
            stands_in_for: None,
            over_memory: None,
        };
        let (server, at) = (id(&named(n)), shop.plane.clock.now());
        let said = ServerApps { server, at, apps: vec![app], tls: ServerTls::default() };
        shop.plane.state.app_states.record(&shop.team, said).await.unwrap();
    }
    shop
}

impl Moving {
    async fn tables(&self) -> Tables {
        let mut tables = Tables::new();
        for n in TEAM {
            let server = if n < FAR { self.edge_server(n).await } else { id(&named(n)) };
            tables.insert(n, self.plane.table(&self.team, &server).await);
        }
        tables
    }

    /// The id of the edge's server at `at(n)`.
    async fn edge_server(&self, n: u8) -> ServerId {
        let servers = self.plane.state.servers.list(&self.team).await.unwrap();
        servers.into_iter().find(|server| server.address == Some(at(n))).unwrap().id
    }

    /// The tables before the move, booked, and after each of `steps`.
    async fn every_step(&self, steps: &[(Step, &str)]) -> Vec<(String, Tables)> {
        let mut all = vec![("none".to_owned(), self.tables().await)];
        self.book().await;
        all.push(("booked".to_owned(), self.tables().await));
        for (step, _) in steps {
            self.takes(*step).await;
            all.push((format!("{step:?}"), self.tables().await));
        }
        all
    }
}

/// What the router of the server at `at(from)` may send on by `table`: a visitor of a host, or a call (no host), each
/// with the server it goes to. A route that arrives or leaves holds what comes.
fn sends(from: u8, table: &RoutingTable) -> BTreeSet<(Option<String>, IpAddr)> {
    let mut sent = BTreeSet::new();
    for route in table.every_route() {
        let to: Vec<IpAddr> = match &route.moving {
            Some(RouteMove::Forwarding { to, .. }) => vec![*to],
            None | Some(RouteMove::Arrived { .. }) => {
                route.servers.iter().filter(|s| s.runs(&route.revision)).map(|s| s.address).collect()
            }
            _ => Vec::new(),
        };
        sent.extend(to.into_iter().map(|to| (Some(route.host.clone()), to)));
    }
    let passes = table.edge.iter().flat_map(|edge| &edge.passes);
    sent.extend(passes.flat_map(|pass| {
        pass.also.iter().chain([&pass.to]).map(|to| (Some(pass.host.clone()), *to)).collect::<Vec<_>>()
    }));
    let calls = table.calls.as_ref().unwrap();
    let on = |n: u8| calls.apps.iter().any(|app| app.server == Some(named(n)));
    if on(from) {
        sent.extend(TEAM.into_iter().filter(|n| *n != from && on(*n)).map(|n| (None, at(n))));
    }
    sent
}

fn lists(table: &RoutingTable, n: u8) -> bool {
    let called = table.calls.iter().flat_map(|calls| &calls.servers);
    table.routers.iter().chain(called).any(|server| server.address == at(n) && server.router_key == key(n))
}

/// Whether `table` lists the key of the server at `at(from)`, and, for a visitor of `host`, believes that server: it
/// forwards here, or is among the servers of the app (`hopped::taken` of the router).
fn takes(table: &RoutingTable, from: u8, host: Option<&str>) -> bool {
    let route = table.routes.iter().find(|route| Some(route.host.as_str()) == host);
    let among = route.is_some_and(|route| route.servers.iter().any(|server| server.address == at(from)));
    lists(table, from) && (host.is_none() || among || table.forwarders.contains(&at(from)))
}

#[tokio::test]
async fn no_server_sends_to_one_that_refuses_it_by_a_table_of_the_step_before_or_after() {
    for steps in [LED_AT_THE_SWITCH, LED_ONCE_IT_RUNS] {
        let all = shop().await.every_step(&steps).await;
        let mut refused = BTreeSet::new();
        for (i, (step, tables)) in all.iter().enumerate() {
            let near = &all[i.saturating_sub(1)..(i + 2).min(all.len())];
            for ((from, table), (other, theirs)) in
                tables.iter().flat_map(|sender| near.iter().map(move |there| (sender, there)))
            {
                for (host, to) in sends(*from, table) {
                    let (n, there) = theirs.iter().find(|(n, _)| at(**n) == to).unwrap();
                    if !lists(table, *n) || !takes(there, *from, host.as_deref()) {
                        refused.insert(format!("{from} at {step} to {n} at {other}: {host:?}"));
                    }
                }
            }
        }
        assert!(refused.is_empty(), "{refused:#?}");
    }
}

/// The servers `table` names beside its own on every route of shop's production, each with whether it is said to run.
fn others(table: &RoutingTable) -> Vec<(String, bool)> {
    let of_shop = table.routes.iter().filter(|route| route.revision == "rev_shop");
    let mut named: Vec<Vec<(String, bool)>> = of_shop
        .map(|route| route.servers.iter().map(|s| (s.id.clone(), s.runs(&route.revision))).collect())
        .collect();
    named.dedup();
    assert!(named.len() < 2, "one answer for every name: {named:?}");
    named.pop().unwrap_or_default()
}

#[tokio::test]
async fn each_end_of_a_move_and_the_spread_name_each_other_from_the_booking_until_it_is_over() {
    let words = SPEC.split_whitespace().collect::<Vec<_>>().join(" ");
    for rule in [
        r#"CASE s = C /\ t.home # C -> {t.home} \cup newHome"#,
        r#"[] s \in {t.home, C} -> {Far}"#,
        r#"Running(s) == {o \in Named(s) : o \in {table[s].home, C} \/ Mode = "early"}"#,
    ] {
        assert!(words.contains(rule), "the model says otherwise: {rule}");
    }
    let all = shop().await.every_step(&LED_ONCE_IT_RUNS).await;
    let [old, new, spread] = [(named(OLD), true), (named(NEW), true), (named(SPREAD), true)];
    let last = all.len() - 1;
    for (i, (step, tables)) in all.iter().enumerate() {
        let (moves, switched) = ((1..last).contains(&i), i > 2);
        let by_spread = match (moves, switched) {
            (_, true) => vec![new.clone()],
            (true, false) => vec![old.clone(), (named(NEW), false)],
            (false, false) => vec![old.clone()],
        };
        assert_eq!(others(&tables[&SPREAD]), by_spread, "the spread, {step}");
        let here = |has: bool| if has { vec![spread.clone()] } else { Vec::new() };
        assert_eq!(others(&tables[&OLD]), here(i < last), "the old home, {step}");
        assert_eq!(others(&tables[&NEW]), here(moves || switched), "the new home, {step}");
        for n in [OLD, NEW] {
            assert!(tables[&n].routes.iter().all(|route| route.spread_from.is_none()), "{n}, {step}");
        }
        // A failover may make the spread the home at any time, with nothing to say so before.
        assert!(believed(&tables[&SPREAD]).contains(&&*named(FAR)), "{step}");
        for (n, table) in tables {
            let called = |server: u8| {
                table.calls.as_ref().unwrap().servers.iter().any(|listed| listed.id == named(server))
            };
            assert_eq!((called(OLD), called(NEW)), (i < last, moves || switched), "{n}, {step}");
        }
    }
}

/// The servers `table` says shop's production may call from.
fn callers(table: &RoutingTable) -> BTreeSet<String> {
    let calls = table.calls.as_ref().unwrap();
    let shop = calls.apps.iter().find(|app| app.revision == "rev_shop").unwrap();
    shop.server.iter().chain(&shop.also_on).cloned().collect()
}

#[tokio::test]
async fn every_table_says_shop_may_call_from_its_home_its_spread_and_both_ends_of_its_move() {
    let shop = shop().await;
    let all = shop.every_step(&LED_ONCE_IT_RUNS).await;
    let last = all.len() - 1;
    for (i, (step, tables)) in all.iter().enumerate() {
        let on = [(OLD, i < last), (NEW, i > 0), (SPREAD, true)];
        let expected: BTreeSet<String> = on.iter().filter(|(_, on)| *on).map(|(n, _)| named(*n)).collect();
        for (n, table) in tables {
            assert_eq!(callers(table), expected, "{n}, {step}");
            assert!(lists(table, SPREAD), "{n}, {step}");
        }
    }
    let unasked = table_for(&shop.plane.state, &shop.team, None).await.ok().unwrap();
    assert_eq!(callers(&unasked), BTreeSet::from([named(NEW), named(SPREAD)]), "one no server asks for");
    let (servers, on) = (&shop.plane.state.servers, id(&named(SPREAD)));
    for (event, gone) in [(SpreadEvent::End, false), (SpreadEvent::Gone, true)] {
        assert!(servers.advance_spread(&shop.app.project, &on, event).await.unwrap());
        servers.names_left(&shop.app.project, &on, shop.plane.clock.now()).await.unwrap();
        for (n, table) in shop.tables().await {
            assert_eq!(
                (callers(&table).contains(&named(SPREAD)), lists(&table, SPREAD)),
                (!gone, !gone),
                "{n}"
            );
        }
    }
}

#[tokio::test]
async fn a_cancelled_move_leaves_every_table_as_it_was() {
    for steps in 0..2 {
        let shop = shop().await;
        let all = shop.every_step(&LED_AT_THE_SWITCH[..steps]).await;
        shop.takes(Step::Is(MoveEvent::Cancel)).await;
        assert_eq!(shop.tables().await, all[0].1, "after {steps} steps");
    }
}

#[tokio::test]
async fn a_table_no_server_asks_for_lists_both_ends_of_a_move_for_calls() {
    let shop = shop().await;
    shop.book().await;
    let table = table_for(&shop.plane.state, &shop.team, None).await.ok().unwrap();
    assert!(lists(&table, OLD) && lists(&table, NEW));
}

/// A reading is of the team and not of who asks: whoever needs the tables of several servers reads once.
#[tokio::test]
async fn one_reading_of_a_team_gives_each_of_three_servers_the_table_it_asks_for_by_itself() {
    let shop = shop().await;
    shop.book().await;
    for (step, _) in &LED_ONCE_IT_RUNS[..2] {
        shop.takes(*step).await;
    }
    let servers = [shop.edge_server(1).await, id(&named(OLD)), id(&named(SPREAD))];
    let (state, now) = (&shop.plane.state, shop.plane.clock.now());
    let read = TeamReading::read(state, &shop.team).await.ok().unwrap();
    let tables = servers.each_ref().map(|server| table_of(&read, Some(server), now));

    let [holder, old, spread] = &tables;
    assert!(holder.edge.as_ref().is_some_and(|edge| !edge.passes.is_empty()), "the edge");
    assert!(old.routes.iter().any(|route| route.moving.is_some()), "the move");
    assert!(spread.routes.iter().any(|route| route.spread_from.is_some()), "the spread");
    for (server, table) in servers.iter().zip(&tables) {
        let alone = shop.plane.table(&shop.team, server).await;
        assert_eq!(tagged(state, table), tagged(state, &alone), "{server}'s");
    }
}
