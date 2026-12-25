//! Where the edge address's holder leads the visitors of an app that moves (decisions 0071 and 0086), as
//! `specs/tla/MovedCertificates.tla` has it (`HolderLeads`): to the server the app leaves until its move is led.

use weft_contracts::{HostRoute, RouteEnvironment};
use weft_domain::{
    AccessPolicy, CustomDomain, Move, MoveCause, MoveEvent, MoveId, Spread, SpreadEvent, SpreadPhase,
    failover,
};
use weft_ports::{DomainStore, MoveStore, SpreadStore};

use super::*;

const SPEC: &str = include_str!("../../../../specs/tla/MovedCertificates.tla");

/// What of the edge address's holder is the server the app moves to, the one it leaves, or neither.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Holder {
    New,
    Old,
    Third,
}

/// The steps a move goes through, each with the model's stage after it.
#[derive(Debug, Clone, Copy)]
enum Step {
    Is(MoveEvent),
    Led,
}

const LED_AT_THE_SWITCH: [(Step, &str); 5] = [
    (Step::Is(MoveEvent::Stage), "booked"),
    (Step::Is(MoveEvent::Switch), "switched"),
    (Step::Led, "led"),
    (Step::Is(MoveEvent::Start), "led"),
    (Step::Is(MoveEvent::End), "done"),
];
const LED_ONCE_IT_RUNS: [(Step, &str); 5] = [
    (Step::Is(MoveEvent::Stage), "booked"),
    (Step::Is(MoveEvent::Switch), "switched"),
    (Step::Is(MoveEvent::Start), "switched"),
    (Step::Led, "led"),
    (Step::Is(MoveEvent::End), "done"),
];

/// The model's `HolderLeads` in its mode "correct": whether visitors come to the new server.
fn leads_to_the_new_one(holder: Holder, stage: &str) -> bool {
    match holder {
        Holder::Old if stage != "done" => false,
        _ => matches!(stage, "led" | "done"),
    }
}

/// A team whose app shop, on `from`, is to move to `to`, beside the holder of the edge address.
struct Moving {
    plane: Plane,
    team: TeamId,
    holder: ServerId,
    from: (ServerId, IpAddr),
    to: (ServerId, IpAddr),
    app: Placement,
    /// The names of the app that moves.
    names: Vec<String>,
}

impl Moving {
    /// shop with a custom domain, and previews placed beside its production: `environment` is the app that moves.
    async fn of(environment: EnvTarget, holds: Holder) -> Self {
        let plane = Plane::new();
        let (team, [holder, _]) = plane.edge("team_a").await;
        for n in 3..=5 {
            let report = AgentReport { takes_spreads: true, ..says(n) };
            plane.says(&team, &id(&format!("srv_x{n}")), &report).await;
        }
        let first = AgentReport { takes_spreads: true, ..says(1) };
        plane.says(&team, &holder, &first).await;
        let held = (holder.clone(), at(1));
        let [third, fourth] = [(id("srv_x3"), at(3)), (id("srv_x4"), at(4))];
        let (from, to) = match holds {
            Holder::New => (third, held),
            Holder::Old => (held, fourth),
            Holder::Third => (third, fourth),
        };
        let project = plane.app(&team, "shop", &from.0).await;
        let domain = CustomDomain::parse("shop.example.com", &[]).unwrap();
        plane.state.custom_domains.add(&project, &domain).await.unwrap();
        let live = RevisionId::parse("rev_shop").unwrap();
        let live = plane.state.deployments.revision(&project, &live).await.unwrap().unwrap();
        let idea = Revision {
            id: RevisionId::parse("rev_idea").unwrap(),
            branch: "idea".to_owned(),
            environment: EnvTarget::Preview,
            ..live
        };
        plane.state.deployments.add_revision(idea).await.unwrap();
        let app = Placement {
            project,
            environment: EnvTarget::Preview,
            server: from.0.clone(),
            memory_mb: 256,
            placed_at: Timestamp::from_millis(0),
        };
        plane.state.servers.place(app.clone()).await.unwrap();
        let table = plane.table(&team, &from.0).await;
        let of_it = |host: &str| host.starts_with("idea-") == (environment == EnvTarget::Preview);
        let names: Vec<String> = table.routes.into_iter().map(|r| r.host).filter(|h| of_it(h)).collect();
        // Production's own, its custom domain and its branch's preview; or the preview's.
        assert_eq!(names.len(), if environment == EnvTarget::Preview { 1 } else { 3 }, "{names:?}");
        let memory_mb = weft_domain::Need::for_environment(environment).memory_mb;
        Self { plane, team, holder, from, to, app: Placement { environment, memory_mb, ..app }, names }
    }

    async fn book(&self) {
        self.books("mov_1", self.app.environment).await;
    }

    async fn takes(&self, step: Step) {
        self.takes_in("mov_1", step).await;
    }

    async fn books(&self, id: &str, environment: EnvTarget) {
        let now = self.plane.clock.now();
        let booking = Move {
            id: MoveId::parse(id).unwrap(),
            team: self.team.clone(),
            project: self.app.project.clone(),
            environment,
            from: self.from.0.clone(),
            to: self.to.0.clone(),
            memory_mb: weft_domain::Need::for_environment(environment).memory_mb,
            phase: weft_domain::MovePhase::Booked,
            cause: MoveCause::Drain,
            booked_at: now,
            changed_at: now,
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(self.plane.state.servers.book(booking).await.unwrap(), "booked");
    }

    async fn takes_in(&self, id: &str, step: Step) {
        let (servers, now) = (&self.plane.state.servers, self.plane.clock.now());
        let id = MoveId::parse(id).unwrap();
        let taken = match step {
            Step::Is(event) => servers.advance(&id, event, now, None).await,
            Step::Led => servers.lead(&id, now).await,
        };
        assert!(taken.unwrap(), "{step:?}");
    }

    async fn holders(&self) -> RoutingTable {
        self.plane.table(&self.team, &self.holder).await
    }

    /// The servers the holder leads each of the app's names to, in turn, itself among them; one answer for them all.
    async fn led_to(&self) -> Vec<IpAddr> {
        let table = self.holders().await;
        let mut led: Vec<Vec<IpAddr>> = self.names.iter().map(|name| leads(&table, name)).collect();
        led.dedup();
        assert_eq!(led.len(), 1, "one answer for {:?}: {led:?}", self.names);
        led.remove(0)
    }

    /// shop spreads to srv_x5 too, which serves it.
    async fn spread(&self) {
        let (servers, now) = (&self.plane.state.servers, self.plane.clock.now());
        let spread = Spread {
            team: self.team.clone(),
            project: self.app.project.clone(),
            server: id("srv_x5"),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: now,
            left_at: None,
        };
        let on = spread.server.clone();
        assert!(servers.spread(spread, failover::cutoff(now)).await.unwrap());
        assert!(servers.advance_spread(&self.app.project, &on, SpreadEvent::Serve).await.unwrap());
    }
}

/// Where the holder, at `at(1)`, whose table is `table`, leads visitors of `host`: as its router reads it, what it
/// passes on comes before what it has a route for.
fn leads(table: &RoutingTable, host: &str) -> Vec<IpAddr> {
    let passes = &table.edge.as_ref().unwrap().passes;
    let of_it: Vec<&EdgePass> = passes.iter().filter(|pass| pass.host == host).collect();
    assert!(of_it.len() < 2, "one word on {host}: {of_it:?}");
    match of_it.first() {
        Some(pass) => {
            let others = std::iter::once(pass.to).chain(pass.also.iter().copied());
            pass.here.then(|| at(1)).into_iter().chain(others).collect()
        }
        None if table.routes.iter().any(|route| route.host == host) => vec![at(1)],
        None => Vec::new(),
    }
}

#[test]
fn the_model_leads_as_these_tests_have_it() {
    let words = SPEC.split_whitespace().collect::<Vec<_>>().join(" ");
    for rule in [
        r#"IF at \in {"led", "done"} \/ (Mode = "placed" /\ at = "switched") THEN New ELSE Old"#,
        r#"CASE s = Old /\ table[s] # "done" -> Old"#,
        r#"[] s = New /\ Mode = "holder" /\ table[s] # "none" -> New [] OTHER -> Leads(table[s])"#,
    ] {
        assert!(words.contains(rule), "the model says otherwise: {rule}");
    }
}

#[tokio::test]
async fn the_holder_leads_an_app_that_moves_where_the_model_does_at_every_step() {
    for holds in [Holder::New, Holder::Old, Holder::Third] {
        for environment in [EnvTarget::Production, EnvTarget::Preview] {
            for steps in [LED_AT_THE_SWITCH, LED_ONCE_IT_RUNS] {
                let moving = Moving::of(environment, holds).await;
                let expected = |stage: &str| match leads_to_the_new_one(holds, stage) {
                    true => vec![moving.to.1],
                    false => vec![moving.from.1],
                };
                assert_eq!(moving.led_to().await, expected("none"), "{holds:?}, {environment:?}: none");
                moving.book().await;
                assert_eq!(moving.led_to().await, expected("booked"), "{holds:?}, {environment:?}: booked");
                for (step, stage) in steps {
                    moving.takes(step).await;
                    let led = moving.led_to().await;
                    assert_eq!(led, expected(stage), "{holds:?}, {environment:?}: {step:?} of {steps:?}");
                }
            }
        }
    }
}

#[tokio::test]
async fn a_spread_productions_old_server_keeps_its_turn_until_its_move_is_led() {
    for holds in [Holder::New, Holder::Third] {
        let moving = Moving::of(EnvTarget::Production, holds).await;
        moving.spread().await;
        moving.book().await;
        let (before, after) = (vec![moving.from.1, at(5)], vec![moving.to.1, at(5)]);
        assert_eq!(moving.led_to().await, before, "{holds:?}: booked");
        for (step, stage) in LED_ONCE_IT_RUNS {
            moving.takes(step).await;
            let expected = if matches!(stage, "led" | "done") { &after } else { &before };
            assert_eq!(&moving.led_to().await, expected, "{holds:?}: {step:?}");
        }
    }
}

/// The server an app leaves sends an authority's challenge on to the new one from the switch, which that one's table
/// may not say yet: the new one, holding the address, must know it for a router's, or it would pass it back
/// (`MovedCertificatesMC.must-fail-bounced.cfg`).
#[tokio::test]
async fn a_new_server_that_holds_the_address_knows_the_old_one_from_the_booking() {
    let moving = Moving::of(EnvTarget::Production, Holder::New).await;
    assert!(!believed(&moving.holders().await).contains(&"srv_x3"));
    moving.book().await;
    let table = moving.holders().await;
    assert!(believed(&table).contains(&"srv_x3"), "{:?}", table.forwarding);
    assert!(table.forwarders.contains(&at(3)) && table.routers.iter().any(|r| r.id == "srv_x3"));
}

/// A preview and the production promoted from it can be one revision with two placements (`SharedMoves.tla`), each moved
/// by a move of its own: only the one that moves is led back.
#[tokio::test]
async fn a_production_and_the_preview_it_was_promoted_from_are_led_each_by_its_own_move() {
    use EnvTarget::{Preview, Production};
    for (moves, other) in [(Production, Preview), (Preview, Production)] {
        let moving = Moving::of(moves, Holder::New).await;
        let idea = RevisionId::parse("rev_idea").unwrap();
        let deployments = &moving.plane.state.deployments;
        // As a promote pointed production at the preview's own revision before it made one of production's.
        let mut alias = deployments.alias(&moving.app.project).await.unwrap();
        let read = alias.version();
        alias.promote(&idea, RevisionStatus::Ready, read).unwrap();
        deployments.save_alias(&moving.app.project, &alias, read).await.unwrap();
        // The other of the two has moved to the holder already.
        moving.books("mov_0", other).await;
        for (step, _) in LED_ONCE_IT_RUNS {
            moving.takes_in("mov_0", step).await;
        }
        moving.book().await;
        let table = moving.holders().await;
        let led = |of: RouteEnvironment| {
            let idea = |r: &&HostRoute| r.revision == "rev_idea" && r.environment == of;
            leads(&table, &table.routes.iter().find(idea).unwrap().host)
        };
        let back = |app: EnvTarget| if app == moves { vec![moving.from.1] } else { vec![at(1)] };
        assert_eq!(led(RouteEnvironment::Production), back(Production), "{moves:?} moves");
        assert_eq!(led(RouteEnvironment::Preview), back(Preview), "{moves:?} moves");
    }
}

/// Its router would pass back what the old one sends on to it (`bins/router/src/edge_moves_tests.rs`).
#[tokio::test]
async fn a_holder_that_said_no_key_answers_an_app_that_comes_to_it_as_before() {
    let moving = Moving::of(EnvTarget::Production, Holder::New).await;
    let report = AgentReport { router_key: None, ..says(1) };
    moving.plane.says(&moving.team, &moving.holder, &report).await;
    moving.book().await;
    assert_eq!(moving.led_to().await, [at(1)]);
    assert!(!believed(&moving.holders().await).contains(&"srv_x3"));
}

#[tokio::test]
async fn a_private_projects_names_are_passed_on_by_nobody_as_it_moves() {
    let moving = Moving::of(EnvTarget::Production, Holder::New).await;
    let private = AccessPolicy { private: true, ..AccessPolicy::default() };
    let projects = &*moving.plane.state.projects;
    assert!(weft_testkit::with_access(projects, &moving.app.project, &private).await.unwrap());
    moving.book().await;
    assert_eq!(moving.holders().await.edge.unwrap().passes, []);
    for (step, _) in LED_ONCE_IT_RUNS {
        moving.takes(step).await;
        assert_eq!(moving.holders().await.edge.unwrap().passes, [], "{step:?}");
    }
}

#[tokio::test]
async fn a_move_that_is_cancelled_leaves_the_edge_leading_to_where_the_app_is() {
    for staged in [false, true] {
        let moving = Moving::of(EnvTarget::Production, Holder::New).await;
        moving.book().await;
        if staged {
            moving.takes(Step::Is(MoveEvent::Stage)).await;
        }
        moving.takes(Step::Is(MoveEvent::Cancel)).await;
        assert_eq!(moving.led_to().await, [moving.from.1], "staged: {staged}");
    }
    // After the switch, the new server fails and the app starts on another.
    let moving = Moving::of(EnvTarget::Production, Holder::Third).await;
    moving.book().await;
    for event in [MoveEvent::Stage, MoveEvent::Switch] {
        moving.takes(Step::Is(event)).await;
    }
    moving.plane.clock.advance(Duration::from_secs(600));
    moving.plane.says(&moving.team, &id("srv_x5"), &says(5)).await;
    let now = moving.plane.clock.now();
    let placed = Placement { server: moving.to.0.clone(), ..moving.app.clone() };
    let servers = &moving.plane.state.servers;
    let failed = servers
        .fail_over(&placed, &id("srv_x5"), placed.memory_mb, failover::cutoff(now), now, "it is quiet")
        .await;
    assert!(failed.unwrap());
    assert_eq!(moving.led_to().await, [at(5)]);
}

#[tokio::test]
async fn a_table_reads_no_more_often_while_an_app_moves() {
    let moving = Moving::of(EnvTarget::Production, Holder::New).await;
    let reads = async || {
        let state = &moving.plane.state;
        let looks = || state.servers.looks() + state.clouds.looks();
        let before = looks();
        moving.holders().await;
        looks() - before
    };
    let before = reads().await;
    moving.book().await;
    assert_eq!(reads().await, before, "booked");
    for (step, _) in LED_ONCE_IT_RUNS {
        moving.takes(step).await;
        assert_eq!(reads().await, before, "{step:?}");
    }
}

#[path = "routing_spread_moves_tests.rs"]
mod spreads;
