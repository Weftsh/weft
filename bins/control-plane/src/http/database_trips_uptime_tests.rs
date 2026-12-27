//! What a pass over every team's productions reads before it checks them, where it then checks each, and what keeping one
//! check costs: every production is checked once a minute, so nearly every check tells its team nothing, and each trip of
//! those is paid once a minute for every production.

#[path = "database_trips_uptime_places_tests.rs"]
mod places;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tracing::Level;
use weft_adapter_fakes::{ManualClock, MemoryCertificates, MemoryResolver, RecordingControlPlaneLog};
use weft_adapter_postgres::{PgStores, Shares};
use weft_application::CanonicalProduction as _;
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{
    AgentReport, Check, CloudKind, CustomDomain, EdgeRecord, EnvTarget, Found, Placement, ProductionAlias,
    Project, ProjectId, Resolved, RevisionId, RevisionStatus, ServerId, TeamId, Timestamp, UptimeChange,
};
use weft_ports::{
    AbuseStore as _, Clock as _, DeploymentStore as _, DomainStore as _, EdgeStore as _, EdgeWritten,
    ProjectStore as _, Recorded, ServerStore as _, TellsOfUptime, UptimeProbe,
};
use weft_testkit::deployment_store::revision;
use weft_testkit::tells_of_servers::word;
use weft_testkit::uptime_store::{answered, failed};

use super::super::server_list_teams_tests::moves;
use super::relay::{Counted, GIVEN_BACK_WITH, Relay, Trip, new_database, run};
use super::{MOST_CALLS, teams, verdict_in};
use crate::domain_checks::DomainChecking;
use crate::fixtures::project;
use crate::posthog_logs::send_on;
use crate::state::{AppState, Postgres};
use crate::telemetry::subscriber;
use crate::uptime::check_every_production;

/// Keeps `check`, which changes nothing, and says what that cost, the connection given back.
async fn kept(relay: &Relay, stores: &PgStores, project: &ProjectId, check: &Check) -> Counted {
    let kept = stores.shares().kept();
    relay.all_given_back(kept).await;
    relay.take();
    assert_eq!(stores.record(stores, project, check, None).await.unwrap(), Recorded::Kept(None));
    relay.all_given_back(kept).await;
    relay.take()
}

/// Keeps `check`, which takes production down, with its word.
async fn goes_down(stores: &PgStores, project: &ProjectId, check: &Check) {
    let Recorded::Untold { change, .. } = stores.record(stores, project, check, None).await.unwrap() else {
        panic!("a change is kept only with its word");
    };
    assert!(matches!(change, UptimeChange::Down { .. }));
    let told = (change, word(check.at.as_millis(), "down"));
    stores.record(stores, project, check, Some(&told)).await.unwrap();
}

#[tokio::test]
async fn a_check_that_changes_nothing_is_kept_in_one_statement() {
    let relay = Relay::to(&new_database("uptime").await).await;
    let stores = PgStores::connect(&relay.url).await.unwrap();
    for n in 0..MOST_CALLS {
        let shop = ProjectId::parse(&format!("prj_shop{n}")).unwrap();
        stores.record(&stores, &shop, &answered(1, 200), None).await.unwrap();
        let mut made = Vec::new();
        for (what, check) in [
            ("up and answered", answered(2, 200)),
            ("up with a first failure", failed(3, "connection refused")),
            ("up after one failure and answered", answered(4, 404)),
        ] {
            made.push((what, kept(&relay, &stores, &shop, &check).await));
        }
        stores.record(&stores, &shop, &answered(5, 502), None).await.unwrap();
        goes_down(&stores, &shop, &answered(6, 502)).await;
        made.push(("down and failed again", kept(&relay, &stores, &shop, &answered(7, 502)).await));
        if made.iter().any(|(_, made)| made.prepares()) {
            continue;
        }
        for (what, made) in made {
            let one = matches!(made.trips.as_slice(), [Trip::Ran(words)] if words != "BEGIN");
            assert!(one, "{what}: {made:?}");
            // How often exactly is held by `database_trips_read_tests.rs`: here, no more than any call's connection.
            assert!(made.pings <= usize::from(GIVEN_BACK_WITH), "{what}: {made:?}");
        }
        return;
    }
    panic!("a check still prepares a statement after {MOST_CALLS} projects");
}

/// What a pass reads, however many productions of however many teams it checks: the projects, which have something in
/// production, and those taken down; then the domains, and, where one has a domain of its own, the edges, placements,
/// moves and servers.
const PASS: usize = 8;

/// A second into a minute.
const AT: u64 = 29_413_440 * 60_000 + 1_000;

/// Every production answers, and where each was asked is kept.
#[derive(Debug, Default)]
struct Answers(Mutex<Vec<String>>);

impl UptimeProbe for Answers {
    async fn check(&self, url: &str) -> Found {
        self.0.lock().unwrap().push(url.to_owned());
        Found::Answered { status: 200, took_ms: 7 }
    }
}

/// A control plane on a real Postgres, with the DNS and the productions it asks.
struct World {
    state: AppState<Postgres>,
    clock: Arc<ManualClock>,
    dns: Arc<MemoryResolver>,
    probe: Arc<Answers>,
}

impl World {
    async fn on(url: &str) -> Self {
        Self::sharing(url, Shares::default()).await
    }

    async fn sharing(url: &str, shares: Shares) -> Self {
        let (dns, clock) = (Arc::new(MemoryResolver::default()), Arc::new(ManualClock::at(AT)));
        let checking = DomainChecking::new(Arc::clone(&dns), MemoryCertificates::default(), false);
        let mut state = teams::plane_sharing(url, shares).await.with_domain_checks(checking);
        state.clock = clock.clone();
        Self { state, clock, dns, probe: Arc::default() }
    }

    /// `team`'s online server `name`, at `address`.
    async fn server(&self, team: &str, name: &str, address: &str) -> ServerId {
        let server = ServerId::parse(&format!("srv_{name}")).unwrap();
        let address = Some(address.parse().unwrap());
        let report = AgentReport { address, ..AgentReport::new("0.3.0", Some(65_536)) };
        assert!(self.state.servers.seen(&server, &id(team), &report, self.clock.now()).await.unwrap());
        server
    }

    /// Every name of `team` points at `address`.
    async fn edge(&self, team: &str, address: &str) {
        let edge = EdgeRecord {
            team: id(team),
            cloud: CloudKind::Hetzner,
            address_id: "1".to_owned(),
            address: address.parse().unwrap(),
            region: None,
            holder: None,
            standby: None,
            routes: Default::default(),
            revision: 1,
            since: self.clock.now(),
            ending: None,
            names_left: None,
            read_at: None,
        };
        assert!(matches!(self.state.servers.start_edge(&edge).await.unwrap(), EdgeWritten::Done(_)));
    }

    /// `team`'s project `name`, as `set` leaves it, with something in production.
    async fn live(&self, team: &str, name: &str, set: impl FnOnce(&mut Project)) -> Project {
        let project = self.made(team, name, set).await;
        let (deployments, serves) = (&self.state.deployments, format!("rev_{name}"));
        let ready = revision(&serves, project.id.as_str(), RevisionStatus::Ready, 0);
        deployments.add_revision(ready).await.unwrap();
        let serves = Some(RevisionId::parse(&serves).unwrap());
        let alias = ProductionAlias::from_parts(serves, Vec::new(), 1, 1, false);
        deployments.save_alias(&project.id, &alias, 0).await.unwrap();
        project
    }

    async fn made(&self, team: &str, name: &str, set: impl FnOnce(&mut Project)) -> Project {
        let mut project = Project { team: id(team), ..project(name) };
        set(&mut project);
        self.state.projects.create(project.clone()).await.unwrap();
        project
    }

    /// `project`'s production runs on `server`.
    async fn runs_on(&self, project: &Project, server: &ServerId) {
        let (project, server, placed_at) = (project.id.clone(), server.clone(), self.clock.now());
        let placement =
            Placement { project, environment: EnvTarget::Production, server, memory_mb: 512, placed_at };
        assert_eq!(self.state.servers.place(placement.clone()).await.unwrap(), Some(placement));
    }

    /// `project` has `domain`, which DNS says is at `address`.
    async fn domain(&self, project: &Project, domain: &str, address: &str) {
        let addresses = vec![address.parse().unwrap()];
        self.dns.answer(domain, Resolved { aliases: Vec::new(), addresses });
        self.state.custom_domains.add(&project.id, &CustomDomain::parse(domain, &[]).unwrap()).await.unwrap();
    }

    /// A pass a minute after what was before: where each production was asked, sorted.
    async fn next_pass(&self) -> Vec<String> {
        self.clock.advance(Duration::from_secs(60));
        self.pass().await
    }

    async fn pass(&self) -> Vec<String> {
        for (project, checked) in check_every_production(&self.state, &self.probe).await {
            assert!(matches!(checked, Ok(Some(_))), "{}: {checked:?}", project.name);
        }
        let mut asked = std::mem::take(&mut *self.probe.0.lock().unwrap());
        asked.sort();
        asked
    }

    /// A pass, and how often the log then said that none was checked.
    async fn pass_that_reads_nothing(&self) -> usize {
        let (subscriber, _events, switch) = subscriber();
        let kept = switch.on(Level::WARN).unwrap();
        let here = tracing::subscriber::set_default(subscriber);
        let checked = check_every_production(&self.state, &self.probe).await;
        assert!(checked.is_empty(), "{checked:?}");
        drop((here, switch));
        let log = RecordingControlPlaneLog::default();
        send_on(kept, log.clone()).await;
        log.sent().iter().filter(|line| line.message() == "no production was checked this minute").count()
    }
}

fn id(team: &str) -> TeamId {
    TeamId::parse(&format!("team_{team}")).unwrap()
}

/// `teams` teams of `each` projects, the first project of each with a domain of its own, the first team in edge mode and
/// the first project of the last on the move.
async fn filled(world: &World, teams: usize, each: usize) {
    for t in 0..teams {
        let team = format!("t{t}");
        let home = world.server(&team, &format!("home{t}"), "198.51.100.1").await;
        for p in 0..each {
            let app = world.live(&team, &format!("app-{t}-{p}"), |_| ()).await;
            world.runs_on(&app, &home).await;
            if p == 0 {
                world.domain(&app, &format!("app-{t}.example"), "198.51.100.1").await;
            }
            if (t + 1, p) == (teams, 0) {
                let next = world.server(&team, "next", "198.51.100.2").await;
                moves(&world.state, &id(&team), &app.id, (&home, &next), world.clock.now(), &[]).await;
            }
        }
    }
    world.edge("t0", "203.0.113.9").await;
}

#[tokio::test]
async fn a_pass_reads_fifty_projects_of_ten_teams_in_as_many_statements_as_one() {
    let mut wrong = String::new();
    for (teams, each) in [(1, 1), (10, 5)] {
        let relay = Relay::to(&new_database(&format!("uptime_pass_{teams}")).await).await;
        let world = World::on(&relay.url).await;
        filled(&world, teams, each).await;
        // The first check of each is kept with more than one statement.
        world.pass().await;
        relay.take();
        assert_eq!(world.next_pass().await.len(), teams * each);
        let made = relay.take();
        // Those of `uptime_checks` and `uptime_standing` claim a check and keep it.
        let read = |trip: &Trip| matches!(trip, Trip::Ran(words) if !words.contains("uptime"));
        let trips: Vec<Trip> = made.trips.into_iter().filter(read).collect();
        let call = format!("a pass over {teams} teams of {each} projects");
        let made = Counted { trips, pings: made.pings };
        wrong.extend(verdict_in("PASS", &call, ("reads", made.trips.len(), PASS), &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// Two teams, the first in edge mode: a domain at the edge address is its production, and nobody else's.
#[tokio::test]
async fn each_production_is_checked_where_its_own_teams_servers_edge_and_moves_have_it() {
    let world = World::on(&new_database("uptime_where").await).await;
    let (edge, theirs, home, next) = ("203.0.113.9", "198.51.100.1", "198.51.100.2", "198.51.100.3");
    world.edge("edge", edge).await;
    let on_edge = world.server("edge", "theirs", theirs).await;
    let (on_home, on_next) =
        (world.server("plain", "home", home).await, world.server("plain", "next", next).await);
    let mut projects = Vec::new();
    let mut expected = Vec::new();
    for (team, name, runs, domains, at) in [
        ("edge", "front", Some(&on_edge), vec![("front.example", edge)], Some("front.example")),
        ("edge", "behind", Some(&on_edge), vec![("behind.example", theirs)], None),
        ("plain", "placed", Some(&on_home), vec![("placed.example", home)], Some("placed.example")),
        ("plain", "at-an-edge", Some(&on_home), vec![("not-ours.example", edge)], None),
        ("plain", "moving", Some(&on_home), vec![("moving.example", next)], Some("moving.example")),
        ("plain", "nowhere", None, vec![("nowhere.example", next)], Some("nowhere.example")),
        ("plain", "at-theirs", None, vec![("at-theirs.example", theirs)], None),
        (
            "plain",
            "both",
            Some(&on_home),
            vec![("www.b.example", home), ("b.example", home)],
            Some("b.example"),
        ),
        (
            "plain",
            "half",
            Some(&on_home),
            vec![("h.example", next), ("www.h.example", home)],
            Some("www.h.example"),
        ),
        ("plain", "bare", Some(&on_home), vec![], None),
    ] {
        let project = world.live(team, name, |_| ()).await;
        if let Some(server) = runs {
            world.runs_on(&project, server).await;
        }
        for (domain, address) in domains {
            world.domain(&project, domain, address).await;
        }
        let host = at.map_or_else(|| world.state.domain_records().host(&project), str::to_owned);
        expected.push(format!("https://{host}/"));
        projects.push(project);
    }
    let moved = &projects.iter().find(|project| project.name.as_str() == "moving").unwrap().id;
    moves(&world.state, &id("plain"), moved, (&on_home, &on_next), world.clock.now(), &[]).await;

    let mut sorted = expected.clone();
    sorted.sort();
    assert_eq!(world.pass().await, sorted);
    let looked = world.dns.asked().len();
    // As a project by itself is read, with the looks of the pass.
    for (project, url) in projects.iter().zip(&expected) {
        assert_eq!(&world.state.uptime().url(project).await.unwrap(), url);
    }
    assert_eq!(world.dns.asked().len(), looked, "looked at again within seconds");

    world.dns.forget("placed.example");
    let gone = world.next_pass().await;
    assert!(!gone.contains(&"https://placed.example/".to_owned()), "a look of the minute before: {gone:?}");
    assert_eq!((gone.len(), world.dns.asked().len()), (projects.len(), 2 * looked));
}

/// A server heard from 20 s before a pass reads it, and a check that starts 45 s into the pass: as it was read, not as
/// offline by then, or its domain would not be known verified.
#[tokio::test]
async fn a_late_check_goes_by_the_servers_that_were_online_when_the_pass_read_them() {
    let world = World::on(&new_database("uptime_late").await).await;
    world.server("a", "home", "198.51.100.1").await;
    let nowhere = world.live("a", "nowhere", |_| ()).await;
    world.domain(&nowhere, "nowhere.example", "198.51.100.1").await;
    world.clock.advance(Duration::from_secs(20));
    let ahead = world.state.read_ahead(std::slice::from_ref(&nowhere)).await.unwrap();
    world.clock.advance(Duration::from_secs(45));
    assert_eq!(ahead.verified_domain(&nowhere).await.unwrap().as_deref(), Some("nowhere.example"));
    assert_eq!(world.dns.asked(), ["nowhere.example"], "looked at as it is checked");
}

#[tokio::test]
async fn what_is_not_checked_has_no_domain_looked_at() {
    let world = World::on(&new_database("uptime_skips").await).await;
    let nothing = world.made("a", "nothing", |_| ()).await;
    let workers = world.live("a", "workers", |project| project.worker_only = true).await;
    let private = world.live("a", "private", |project| project.access.private = true).await;
    let down = world.live("a", "down", |_| ()).await;
    for project in [&nothing, &workers, &private, &down] {
        world.domain(project, &format!("{}.example", project.name), "198.51.100.1").await;
    }
    let (reason, at) = ("Phishing for a bank's customers".to_owned(), Timestamp::from_millis(AT));
    let takedown = Takedown { project: down.id.clone(), by: TakenDownBy::Operator, reason, at };
    world.state.reports.take_down(&takedown).await.unwrap();
    assert_eq!(world.pass().await, [""; 0]);
    assert_eq!(world.dns.asked(), [""; 0]);
}

/// A minute claimed and not checked is one no other control plane checks either, and a production whose domains could not
/// be read is not known to be at its name on Weft's domain.
#[tokio::test]
async fn a_pass_that_cannot_read_one_of_them_claims_no_minute_and_says_so_once() {
    let url = new_database("uptime_unread").await;
    let world = World::on(&url).await;
    filled(&world, 2, 2).await;
    for table in [
        "projects",
        "revisions",
        "aliases",
        "takedowns",
        "domains",
        "edges",
        "placements",
        "moves",
        "servers",
    ] {
        run(&url, &format!("ALTER TABLE {table} RENAME TO away")).await;
        assert_eq!(world.pass_that_reads_nothing().await, 1, "without {table}");
        assert!(world.probe.0.lock().unwrap().is_empty(), "without {table}");
        run(&url, &format!("ALTER TABLE away RENAME TO {table}")).await;
    }
    assert_eq!(World::on(&url).await.pass().await.len(), 4, "another control plane has the minute");
}
