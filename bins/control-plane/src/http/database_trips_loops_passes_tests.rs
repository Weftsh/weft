//! What one pass of each of the control plane's loops is, over teams that give it something to look at and nothing to
//! change, and what it sends to the database (`database_trips_loops_tests`).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use weft_adapter_fakes::{ManualClock, MemoryDns};
use weft_application::{LookedAfter, NewProject, Rereads};
use weft_domain::billing::quantity;
use weft_domain::{
    AgentReport, CloudKind, CustomDomain, Found, PlanStanding, ProjectSlug, TeamBilling, TeamId, Timestamp,
    WebhookEventType,
};
use weft_ports::{Clock as _, ServerStore as _, UptimeProbe};
use weft_testkit::billing_store::save;
use weft_testkit::{heard_on_every_thread, traced_through};

use super::super::relay::{Counted, Relay, Trip, new_database, run};
use super::super::teams;
use super::{everything_on, switched};
use crate::project_deletion::DeleteProject as _;
use crate::state::{AppState, Postgres};

/// The most passes before every connection has seen a loop's statements. The pool hands out its ten in an order that
/// changes and a loop has up to thirty, so forty passes, enough for the calls, can be just too few.
const MOST_PASSES: usize = 200;

/// How the teams are as a loop is counted, one after another: nothing changes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Now {
    /// Every server calls in, and nothing is under way.
    Steady,
    /// Every production is booked to move, and every team's names are at an edge address.
    Moving,
    /// No agent has called in for two minutes, and every router answers.
    Quiet,
}

impl Now {
    /// When the loop called `name` has something to look at.
    pub(super) fn of(name: &str) -> Self {
        match name {
            "edge" | "moves" => Self::Moving,
            "servers' standing" | "failover" => Self::Quiet,
            _ => Self::Steady,
        }
    }
}

/// Every production and every router answers.
#[derive(Debug)]
struct Answers;

impl UptimeProbe for Answers {
    async fn check(&self, _: &str) -> Found {
        Found::Answered { status: 200, took_ms: 7 }
    }
}

/// A control plane with everything on, behind a relay, and its teams.
pub(super) struct World {
    relay: Relay,
    pub(super) state: AppState<Postgres>,
    clock: Arc<ManualClock>,
    dns: MemoryDns,
    logins: &'static [&'static str],
    each: usize,
    now: Now,
}

impl World {
    /// With `teams` teams of `each` servers and as many projects, whose plans are on, and who each deleted a project just
    /// now.
    pub(super) async fn of(teams: usize, each: usize) -> Self {
        Self::on(&new_database(&format!("loops_{teams}_{each}")).await, teams, each).await
    }

    /// The same on the database at `url`, with nothing in it yet.
    pub(super) async fn on(url: &str, teams: usize, each: usize) -> Self {
        let relay = Relay::to(url).await;
        let clock = Arc::new(ManualClock::at(teams::NOW));
        let mut state = teams::plane(&relay.url).await.with_secret_keys(switched());
        state.clock = clock.clone();
        match teams {
            2 => drop(teams::two_teams(&state, each).await),
            _ => teams::ten_teams(&state).await,
        }
        let logins = &teams::TEN[..teams];
        for team in logins.iter().map(|login| team(login)) {
            deletes_a_project(&state, &team).await;
            let servers = state.servers.list(&team).await.unwrap().len();
            let on = TeamBilling {
                customer: Some(format!("cus_{team}")),
                subscription: Some(format!("sub_{team}")),
                item: Some(format!("si_{team}")),
                standing: PlanStanding::Active,
                quantity: quantity(servers as u64),
                period_end: Some(clock.now().plus(Duration::from_secs(30 * 24 * 60 * 60))),
                ..TeamBilling::new(team)
            };
            save(&*state.billing, &on).await;
        }
        let state = everything_on(state);
        Self { relay, state, clock, dns: MemoryDns::default(), logins, each, now: Now::Steady }
    }

    /// Goes on to `now`, through all that is between.
    pub(super) async fn becomes(&mut self, now: Now) {
        if self.now < Now::Moving && now >= Now::Moving {
            for login in self.logins {
                teams::booked(&self.state, login, self.each).await;
                self.has_an_edge(&team(login)).await;
            }
        }
        if self.now < Now::Quiet && now >= Now::Quiet {
            self.clock.advance(Duration::from_secs(120));
        }
        self.now = now;
    }

    /// Turns edge mode on for `team`, at a server Weft makes for it.
    async fn has_an_edge(&self, team: &TeamId) {
        let (state, kind) = (&self.state, CloudKind::Hetzner);
        let (cloud, release) =
            (state.provider(kind).unwrap(), super::super::super::servers::release(state, team));
        let (made, _) = state.clouds(team).create_server(cloud, kind, &release, None).await.unwrap();
        let report = AgentReport { edge_ready: true, ..AgentReport::new("0.3.0", Some(4_096)) };
        assert!(state.servers.seen(&made.id, team, &report, self.clock.now()).await.unwrap());
        state.edge(team).enable(cloud, kind).await.unwrap();
    }

    /// Waits until every connection is back in the pool, with all it sends on its way there.
    pub(super) async fn all_given_back(&self) {
        self.relay.all_given_back(self.state.servers.shares().kept()).await;
    }

    /// What one pass of the loop called `name` makes, once every connection it gets has prepared its statements.
    pub(super) async fn count(&self, name: &str) -> Counted {
        // What came before, such as another loop's pass, is no part of this one, and neither is it of the next.
        self.all_given_back().await;
        self.relay.take();
        for _ in 0..MOST_PASSES {
            self.pass(name).await;
            self.all_given_back().await;
            let mut made = self.relay.take();
            if name == "uptime" {
                made.trips.retain(|trip| !claims_a_minute(trip));
            }
            if !made.prepares() {
                assert!(!made.trips.is_empty(), "a pass of the {name} loop had nothing to look at");
                return made;
            }
        }
        panic!("the {name} loop still prepares a statement after {MOST_PASSES} passes");
    }

    /// One pass of the loop called `name`. One that failed on the way is no measure: those here say so in the log alone,
    /// and the others are asked.
    pub(super) async fn pass(&self, name: &str) {
        let state = &self.state;
        match name {
            "Stripe's events" => crate::stripe_events::handle_due(state).await,
            "referrals" => crate::referral_pass::pass(state).await,
            "background jobs' upkeep" => crate::job_upkeep::pass(state).await,
            "uploads' sweep" => drop(crate::upload_sweep::sweep(state).await),
            "gone previews' builds" => crate::gone_builds::look(state).await,
            "deleted projects' sweep" => Postgres::clear_left_behind(state).await.unwrap(),
            "SSH keys given up" => {
                crate::ssh_keys_given_up::turn(state, &watch::channel(false).1).await;
            }
            "deleted branches' previews" => crate::deleted_branches::look(state).await,
            "services' backups" => assert_eq!(state.marketplace().back_up_what_is_due().await, Ok(vec![])),
            "alerts" => drop(crate::alerts::send(state).await.unwrap()),
            "active teams" => crate::team_active::pass(state).await,
            "webhooks" => {
                crate::hooks::fail_quiet_deploys(state).await;
                crate::hooks::send(state).await.unwrap();
            }
            "uptime" | "reputation" | "secret key's pass" | "names" => self.pass_over_projects(name).await,
            _ => self.pass_over_servers(name).await,
        }
    }

    async fn pass_over_projects(&self, name: &str) {
        let state = &self.state;
        match name {
            "uptime" => {
                let checked = crate::uptime::check_every_production(state, &Arc::new(Answers)).await;
                assert!(checked.iter().all(|(_, checked)| checked.is_ok()), "{checked:?}");
            }
            "reputation" => {
                // None asked about yet, as a control plane starts: every address is due.
                let pass = crate::reputation::pass(state, &mut Default::default()).await.unwrap();
                assert_eq!(pass.asked.len(), self.logins.len() * self.each);
            }
            "secret key's pass" => {
                let passed = crate::rekeying::pass(state, &state.secret_keys.as_ref().unwrap().sealer).await;
                assert!(passed.iter().all(|(_, pass)| *pass == Default::default()), "{passed:?}");
            }
            _ => {
                let pass = crate::names::publish_once(state, &self.dns, false).await.unwrap();
                assert!(!pass.wanted.is_empty() && pass.refused.is_empty(), "{pass:?}");
            }
        }
    }

    async fn pass_over_servers(&self, name: &str) {
        let (state, long_ago) = (&self.state, Timestamp::from_millis(0));
        match name {
            "autoscaler" => {
                let looked = crate::autoscaler::autoscale_every_team(state).await;
                let well =
                    |one: &Result<LookedAfter, String>| one.as_ref().is_ok_and(|l| l.failed.is_empty());
                assert!(looked.iter().all(|(_, one)| well(one)), "{looked:?}");
            }
            "billing" => {
                let passed = state.plan().unwrap().pass(&mut Rereads::default()).await.unwrap();
                assert!(passed.is_empty(), "{passed:?}");
            }
            "edge" => {
                let looked = crate::edge::edge_every_team(state, &Answers, long_ago).await;
                assert!(looked.iter().all(|(_, told)| told == &Ok(Vec::new())), "{looked:?}");
            }
            "moves" => {
                let stepped = crate::moving::step_every_team(state).await;
                assert!(stepped.iter().all(|(_, one)| one == &Ok(false)), "{stepped:?}");
            }
            "servers' standing" => {
                let looked = crate::offline::look_at_every_server(state, &Answers).await.unwrap();
                assert!(looked.unfinished.is_empty(), "{looked:?}");
            }
            "failover" => {
                let passed = crate::failover::fail_over_every_failed_server(state, &Answers, long_ago).await;
                assert!(passed.as_ref().is_ok_and(Vec::is_empty), "{passed:?}");
            }
            other => panic!("say here what a pass of the {other} loop is"),
        }
    }
}

/// What a look at the servers makes for two teams of `each`, whose webhooks have the event of every one that is offline,
/// and how many of a team's are.
async fn a_look_with_all_told(each: usize) -> (Counted, usize) {
    const LOOK: &str = "servers' standing";
    let mut world = World::of(2, each).await;
    world.becomes(Now::of(LOOK)).await;
    let (state, mut hooks) = (&world.state, Vec::new());
    for login in world.logins {
        let (team, offline) = (team(login), [WebhookEventType::ServerOffline]);
        let made = state.hooks().create(&team, "https://hooks.example.com/weft", &offline, true).await;
        hooks.push((team, made.unwrap().endpoint.id));
    }
    let queued = async || {
        let mut queued = Vec::new();
        for (team, hook) in &hooks {
            queued.push(state.hooks().deliveries(team, hook).await.unwrap().len());
        }
        queued
    };
    world.pass(LOOK).await;
    let told = queued().await;
    assert_eq!(told[0], told[1], "as many of each team's");
    let made = world.count(LOOK).await;
    assert_eq!(queued().await, told, "a later look has nothing to add");
    (made, told[0])
}

/// Each offline server cost a transaction for each webhook, every half minute for an hour, that found the event there.
#[tokio::test]
async fn a_look_whose_webhooks_have_every_event_costs_the_same_for_ten_servers_as_for_one() {
    let (few, many) = tokio::join!(a_look_with_all_told(1), a_look_with_all_told(10));
    assert!(few.1 >= 1 && many.1 >= few.1 + 9, "{} and {} offline", few.1, many.1);
    assert_eq!(many.0.trips.len(), few.0.trips.len(), "{:?}", many.0.trips);
}

/// `teams` teams of one, each with a build of its production that waits, and that production with less memory than its
/// project says, or not. None has a move, a drain or a spread.
async fn deploys_wait(teams: usize, short: bool) -> (World, String) {
    let url = new_database(&format!("moves_short_{teams}_{short}")).await;
    let world = World::on(&url, teams, 1).await;
    run(&url, "UPDATE servers SET takes_memory = true").await;
    if short {
        run(&url, "UPDATE projects SET memory_production_mb = 2048").await;
    }
    (world, url)
}

/// How many teams a pass over the moves takes a turn for, and how often it asks what waits: the look at every team once,
/// and each turn once for its own team.
async fn asks_what_waits(teams: usize, short: bool) -> (usize, usize) {
    let (world, _) = deploys_wait(teams, short).await;
    let made = world.count("moves").await;
    let asks = |trip: &&Trip| matches!(trip, Trip::Ran(words) if words.contains(" FROM jobs WHERE project = ANY($1)"));
    let asked = made.trips.iter().filter(asks).count();
    (crate::moving::step_every_team(&world.state).await.len(), asked)
}

#[tokio::test]
async fn a_pass_over_moves_asks_what_waits_once_and_once_a_turn_and_only_where_an_app_has_too_little_memory()
{
    let (enough, two, ten) =
        tokio::join!(asks_what_waits(2, false), asks_what_waits(2, true), asks_what_waits(10, true));
    assert_eq!([enough, two, ten], [(0, 0), (2, 1 + 2), (10, 1 + 10)]);
}

/// As where nothing else that is due can be told: each team with a move takes its turn, and no other.
#[tokio::test]
async fn a_pass_over_moves_that_cannot_read_what_waits_goes_on_and_says_so() {
    heard_on_every_thread();
    let (world, url) = deploys_wait(2, true).await;
    teams::booked(&world.state, "octocat", 1).await;
    run(&url, "ALTER TABLE jobs RENAME TO away").await;
    let (turns, said) = traced_through(crate::moving::step_every_team(&world.state)).await;
    assert_eq!(turns, [(team("octocat"), Ok(false))]);
    let warned = said.iter().filter(|line| format!("{line:?}").contains("each takes its turn")).count();
    assert_eq!(warned, 1, "{said:?}");
}

/// What a pass of the autoscaler makes for `teams` teams of one, whose productions a domain pins to their server or not.
async fn a_pass_over_pools(teams: usize, pinned: bool) -> usize {
    let url = new_database(&format!("pools_{teams}_{pinned}")).await;
    let world = World::on(&url, teams, 1).await;
    for login in world.logins.iter().filter(|_| pinned) {
        let project = world.state.projects().get(&team(login), teams::PROJECT).await.unwrap().id;
        let apex = CustomDomain::parse(&format!("{login}.example"), &[]).unwrap();
        weft_ports::DomainStore::add(&*world.state.custom_domains, &project, &apex).await.unwrap();
    }
    world.count("autoscaler").await.trips.len()
}

/// Each team with a domain at its server's address had its servers listed once more, and the moves off them read.
#[tokio::test]
async fn a_team_whose_production_is_pinned_costs_a_pass_no_more_than_one_whose_is_not() {
    let (two, ten) = tokio::join!(a_pass_over_pools(2, false), a_pass_over_pools(10, false));
    let (two_pinned, ten_pinned) = tokio::join!(a_pass_over_pools(2, true), a_pass_over_pools(10, true));
    assert!(two_pinned > two, "{two_pinned} and {two}: what a server forwards was not asked");
    assert_eq!(ten_pinned - two_pinned, ten - two, "{two} and {ten}, pinned {two_pinned} and {ten_pinned}");
}

/// Whether `trip` is a check's claim of its minute (`UptimeStore::claim`), which is all that a check does once the minute
/// is claimed. The loop makes one for each production that is due, and what else it asks is the pass's own.
fn claims_a_minute(trip: &Trip) -> bool {
    matches!(trip, Trip::Ran(words) if words.starts_with("INSERT INTO uptime_checks (project, minute) "))
}

#[test]
fn of_an_uptime_pass_only_the_claims_of_a_minute_are_not_counted() {
    let ran = |sql: &str| claims_a_minute(&Trip::Ran(sql.to_owned()));
    assert!(ran("INSERT INTO uptime_checks (project, minute) VALUES ($1, $2) ON CONFLICT"));
    for read in [
        "SELECT down, since FROM uptime_standing WHERE project = $1",
        "SELECT minute, at FROM uptime_checks WHERE project = $1",
        "INSERT INTO uptime_checks (project, minute, at, status) VALUES ($1, $2, $3, $4)",
        "DELETE FROM uptime_checks WHERE project = $1 AND minute < $2",
    ] {
        assert!(!ran(read), "{read}");
    }
}

fn team(login: &str) -> TeamId {
    TeamId::parse(&format!("team_{login}")).unwrap()
}

async fn deletes_a_project(state: &AppState<Postgres>, team: &TeamId) {
    let gone = NewProject {
        name: "gone".to_owned(),
        repo: "acme/gone".to_owned(),
        root_directory: None,
        production_branch: None,
        dockerfile_path: None,
        node_version: None,
    };
    state.projects().create(team, &gone).await.unwrap();
    Postgres::delete_project(state, team, &ProjectSlug::parse("gone").unwrap()).await.unwrap();
}

/// What a pass of the autoscaler makes for `teams` teams of one with a cloud account, whose plans are on or who have none.
async fn a_pass_over_plans(teams: usize, on: bool) -> usize {
    let url = new_database(&format!("plans_{teams}_{on}")).await;
    let world = World::on(&url, teams, 1).await;
    if !on {
        run(&url, "DELETE FROM billing").await;
    }
    world.count("autoscaler").await.trips.len()
}

/// Each team without a plan had its servers, its connections and what its clouds made read once more, to count them.
#[tokio::test]
async fn a_team_without_a_plan_costs_a_pass_no_more_than_one_whose_plan_is_on() {
    let (two_on, ten_on) = tokio::join!(a_pass_over_plans(2, true), a_pass_over_plans(10, true));
    let (two, ten) = tokio::join!(a_pass_over_plans(2, false), a_pass_over_plans(10, false));
    assert_eq!(ten - two, ten_on - two_on, "{two} and {ten}, with a plan on {two_on} and {ten_on}");
    assert_eq!(
        two,
        two_on + 1,
        "which servers are connected over SSH is asked where a team is under a cap alone"
    );
}
