//! How many times one pass of each of the control plane's own loops goes to the database, held to a number each, as the
//! dashboard's calls are. A loop looks after every team at once, every half minute or so: a read for each project, or for
//! each team, is a pass that gets slower with every customer, and nobody waits for it on a page to see that.

#[path = "database_trips_loops_builds_tests.rs"]
mod builds;
#[path = "database_trips_loops_history_tests.rs"]
mod history;
#[path = "database_trips_loops_passes_tests.rs"]
mod passes;
#[path = "database_trips_loops_reputation_tests.rs"]
mod reputation;

use std::collections::BTreeSet;
use std::future::ready;
use std::sync::Arc;

use weft_adapter_fakes::{
    CannedProbe, FakeGitHubApp, FakeReputation, FakeStripe, MemoryChangeFeed, MemoryInstallations,
    MemoryMailer, PLAN_PRICE, RecordingAnalytics,
};
use weft_adapter_fetch::HttpProbe;
use weft_domain::{AgentReport, CloudKind, EdgeAsked, ServerId, Standing, TeamId, Timestamp};
use weft_ports::{ComputeProvider as _, EdgeStore as _, ServerStore as _};
use weft_testkit::{heard_on_every_thread, traced_through};

use self::passes::{Now, World};
use super::relay::{Trip, new_database, run};
use super::{teams, verdict_in};
use crate::changes::Changes;
use crate::config::Config;
use crate::loops::Loops;
use crate::secret_keys::{BEFORE, SecretKeys};
use crate::state::{AppState, Stores};

/// A loop by the name it is started with, the trips of one pass for each of `SIZES`, and the issue that mends one whose
/// trips are not the same for all three.
type Row = (&'static str, [usize; 3], Option<u32>);

/// What the three numbers of a row are for: two teams of 1 server and 1 project each, two of 50 and 50, and ten of 1 and 1.
const SIZES: [(usize, usize); 3] = [(2, 1), (2, 50), (10, 1)];

/// Each loop that goes to the database by itself. A pass is one with something to look at and nothing to change. What a
/// loop then does for an item that is due is no part of it: a webhook sent, an upload swept, a check of a production.
/// A line between any two rows keeps two changes to neighbours apart for git.
const LOOPS: &[Row] = &[
    ("autoscaler", [17, 17, 25], Some(1239)),
    // Each plan's quantity, kept to the team's connected servers.
    ("billing", [2, 2, 2], None),
    // Those kept and not yet handled.
    ("Stripe's events", [1, 1, 1], None),
    // Those whose paid invoice was never heard of.
    ("referrals", [1, 1, 1], None),
    // Each team's edge, and who holds its address.
    ("edge", [12, 12, 12], None),
    // What is past its keeping: jobs, answers under idempotency keys, and sessions.
    ("background jobs' upkeep", [3, 3, 3], None),
    // Folders that were uploaded and are due to go.
    ("uploads' sweep", [1, 1, 1], None),
    // What is left in the teams' buckets of deployments that are gone.
    ("gone previews' builds", [3, 3, 3], None),
    // Rows written for a project after it was deleted.
    ("deleted projects' sweep", [30, 30, 30], None),
    // Weft's own, once a server's agent has called in after the install.
    ("SSH keys given up", [1, 1, 1], None),
    // Those whose branch went from GitHub a week ago.
    ("deleted branches' previews", [1, 1, 1], None),
    // Apps on their way between servers, drains and spreads.
    ("moves", [9, 9, 9], None),
    // Which servers went offline or came back.
    ("servers' standing", [3, 3, 3], None),
    // The emails that wait.
    ("alerts", [1, 1, 1], None),
    // Which teams still run an app or pay, said once a day.
    ("active teams", [7, 7, 7], None),
    // The deliveries that are due.
    ("webhooks", [5, 5, 5], None),
    // The apps of servers that went quiet.
    ("failover", [4, 4, 4], None),
    // Each production, checked from outside.
    ("uptime", [8, 8, 8], None),
    // The productions to ask Google's Web Risk about.
    ("reputation", [3, 3, 3], None),
    // What is still sealed under the key before.
    ("secret key's pass", [8, 8, 8], None),
    // The zone, brought to where apps run.
    ("names", [14, 14, 14], None),
];

/// Each loop that needs no number, and why.
const UNCOUNTED: [(&str, &str); 6] = [
    ("other control planes' changes", "it waits for a message, and reads nothing"),
    ("Stripe's endpoint", "it asks Stripe alone, once a day"),
    ("GitHub App's events", "it asks GitHub alone, once a day"),
    ("telemetry", "it waits for an event, and reads the one project that is about"),
    ("name server over UDP", "it answers from memory"),
    ("name server over TCP", "it answers from memory"),
];

#[tokio::test]
async fn each_loop_makes_its_number_of_trips_for_two_teams_of_one() {
    hold(0).await;
}

#[tokio::test]
async fn each_loop_makes_its_number_of_trips_for_two_teams_of_fifty() {
    hold(1).await;
}

#[tokio::test]
async fn each_loop_makes_its_number_of_trips_for_ten_teams_of_one() {
    hold(2).await;
}

/// Counts a pass of every loop for the teams of `SIZES[size]`, and says all that is wrong at once.
async fn hold(size: usize) {
    let (teams, each) = SIZES[size];
    let mut world = World::of(teams, each).await;
    let mut rows = LOOPS.to_vec();
    rows.sort_by_key(|(name, ..)| Now::of(name));
    let mut wrong = String::new();
    println!("a pass over {teams} teams of {each}");
    for (name, numbers, _) in rows {
        world.becomes(Now::of(name)).await;
        let made = world.count(name).await;
        println!("{name:>27} {:>4}", made.trips.len());
        let pass = format!("A pass of the {name} loop over {teams} teams of {each}");
        let trips = ("trips to the database", made.trips.len(), numbers[size]);
        wrong.extend(verdict_in("LOOPS", &pass, trips, &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// The code against `specs/tla/SpreadTable.tla`: a failover makes a spread the app's home in one transaction, so with the
/// placements read first an app could be on none of the servers it runs on (`SpreadTableMC.must-fail-placements.cfg`),
/// and with the moves before them one that switches in between would have left the server that still forwards for it.
/// Each is read once, for all teams and before any look.
#[tokio::test]
async fn a_pass_of_the_autoscaler_reads_spreads_then_placements_then_moves() {
    let made = World::of(2, 1).await.count("autoscaler").await;
    let tables = ["spreads", "projects", "placements", "moves"];
    let read = |trip: &Trip| {
        let Trip::Ran(words) = trip else { return None };
        tables.into_iter().find(|table| words.contains(&format!(" FROM {table} ")))
    };
    let asked: Vec<&str> = made.trips.iter().filter_map(read).collect();
    assert_eq!(asked, tables, "{:?}", made.trips);
}

/// A server of `team_octocat` that does not read back, and one made for it in a cloud, are left out and said: its team is
/// looked at without them, and `team_hubot`'s look destroys what it would have.
#[tokio::test]
async fn a_server_that_does_not_read_back_costs_no_other_team_its_look_at_the_pool() {
    heard_on_every_thread();
    let url = new_database("autoscaler_unreadable").await;
    let state = teams::plane(&url).await;
    teams::two_teams(&state, 1).await;
    let [ours, theirs] = ["team_octocat", "team_hubot"].map(|id| TeamId::parse(id).unwrap());
    let cloud = state.provider(CloudKind::Hetzner).unwrap();
    let release = super::super::servers::release(&state, &theirs);
    let (made, _) =
        state.clouds(&theirs).create_server(cloud, CloudKind::Hetzner, &release, None).await.unwrap();
    let unread = ServerId::parse("srv_dozing").unwrap();
    let report = AgentReport::new("0.3.0", Some(4_096));
    for (server, team) in [(&made.id, &theirs), (&unread, &ours)] {
        assert!(state.servers.seen(server, team, &report, state.clock.now()).await.unwrap());
    }
    let (active, draining) = (Standing::Active, Standing::Draining);
    assert!(state.servers.stand(&made.id, active, draining, false).await.unwrap());
    assert!(state.servers.retire(&made.id).await.unwrap());
    run(&url, &format!("UPDATE servers SET standing = 'dozing' WHERE id = '{unread}'")).await;
    let moon = "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at) \
                VALUES ('srv_moon', 'team_octocat', 'the-moon', '1', 'fra1', 1)";
    run(&url, moon).await;

    let (looks, said) = traced_through(crate::autoscaler::autoscale_every_team(&state)).await;
    let wrote = |team: &TeamId| {
        let (_, look) = looks.iter().find(|(looked_at, _)| looked_at == team).unwrap();
        let look = look.as_ref().unwrap();
        assert_eq!(look.failed, [""; 0], "{team}");
        look.wrote.iter().map(|entry| entry.what.clone()).collect::<Vec<_>>()
    };
    assert_eq!(wrote(&theirs), [format!("destroyed {} in hetzner", made.id)]);
    // As it would with every row read: a preview waits, and none of its servers takes previews.
    let added = wrote(&ours);
    assert!(added.len() == 1 && added[0].starts_with("added srv_"), "{added:?}");
    let left_out = said.iter().filter(|line| line.fields.contains_key("left_out"));
    let rows: Vec<&str> = left_out.map(|line| line.fields["rows"].as_str()).collect();
    // Once a process each: the first by the read that says which teams to look at, the second by the pass's own.
    assert_eq!(rows, ["srv_dozing", "srv_moon"]);
}

/// A pass that cannot read every team's moves, servers or spreads takes nobody's turn, and says why.
#[tokio::test]
async fn a_pass_over_moves_that_cannot_look_is_left_to_the_next() {
    let url = new_database("moves_unread").await;
    let state = teams::plane(&url).await;
    teams::two_teams(&state, 1).await;
    teams::booked(&state, "octocat", 1).await;
    let still = vec![(TeamId::parse("team_octocat").unwrap(), Ok(false))];
    for table in ["moves", "servers", "spreads"] {
        run(&url, &format!("ALTER TABLE {table} RENAME TO away")).await;
        let turns = crate::moving::step_every_team(&state).await;
        assert!(!turns.is_empty() && turns.iter().all(|(_, turn)| turn.is_err()), "{table}: {turns:?}");
        run(&url, &format!("ALTER TABLE away RENAME TO {table}")).await;
        assert_eq!(crate::moving::step_every_team(&state).await, still, "{table}");
    }
}

/// An edge whose account or servers a pass cannot read waits for the next pass, said of no team and once by each half that
/// reads them, and an address that was asked for and that no edge holds is looked at all the same: given back, or said
/// to be there still.
#[tokio::test]
async fn edges_whose_accounts_or_servers_cannot_be_read_wait_and_other_addresses_do_not() {
    for (table, halves, became) in [
        ("cloud_servers", 2, "gave "),
        ("placements", 1, "gave "),
        ("team_cloud_accounts", 1, "hetzner still holds "),
    ] {
        let url = new_database("edges_unreadable").await;
        let state = teams::plane(&url).await;
        teams::two_teams(&state, 1).await;
        let team = TeamId::parse("team_octocat").unwrap();
        let (cloud, kind) = (state.provider(CloudKind::Hetzner).unwrap(), CloudKind::Hetzner);
        let release = super::super::servers::release(&state, &team);
        let (made, _) = state.clouds(&team).create_server(cloud, kind, &release, None).await.unwrap();
        let report = AgentReport { edge_ready: true, ..AgentReport::new("0.3.0", Some(4_096)) };
        assert!(state.servers.seen(&made.id, &team, &report, state.clock.now()).await.unwrap());
        state.edge(&team).enable(cloud, kind).await.unwrap();
        let left = cloud.create_address("provider-token", "fra1", "left over").await.unwrap();
        let asked = EdgeAsked {
            team: team.clone(),
            cloud: kind,
            label: "left over".to_owned(),
            at: Timestamp::from_millis(0),
            before: Vec::new(),
            made: Some((left.id, left.address)),
            told: false,
        };
        state.servers.ask_address(&asked).await.unwrap();
        run(&url, &format!("ALTER TABLE {table} RENAME TO {table}_away")).await;

        let (probe, long_ago) = (CannedProbe::default(), Timestamp::from_millis(0));
        let looked = crate::edge::edge_every_team(&state, &probe, long_ago).await;
        let unread: Vec<_> = looked.iter().filter(|(whose, _)| whose.is_none()).collect();
        assert_eq!(unread.len(), halves, "{table}: {looked:?}");
        assert!(looked.iter().all(|(whose, told)| whose.is_none() == told.is_err()), "{table}: {looked:?}");
        let wrote: Vec<_> = looked.iter().filter_map(|(_, told)| told.as_ref().ok()).flatten().collect();
        assert!(wrote.len() == 1 && wrote[0].what.starts_with(became), "{table}: {looked:?}");
    }
}

/// A connection on its way back to the pool may prepare again what visitors wait for most, and forgets another statement
/// for each (`crates/adapters/postgres/src/prepared.rs`). Counted in the next pass, that is a trip its loop never made.
#[tokio::test]
async fn a_pass_is_counted_once_every_connection_it_had_is_back() {
    let world = World::of(2, 1).await;
    for name in ["alerts", "webhooks", "uptime"] {
        world.count(name).await;
        // Asked at once: a wait, however short, would give it the time to come back.
        let back = tokio::select! {
            biased;
            () = world.all_given_back() => true,
            () = ready(()) => false,
        };
        assert!(back, "a connection of the {name} loop's pass was still on its way back");
    }
}

/// The keys of a control plane that has just switched to a new secret key.
fn switched() -> SecretKeys {
    let before = |name: &str| (name == BEFORE).then(|| "1".repeat(64));
    SecretKeys::from_env(Some(&"2".repeat(64)), before).unwrap().unwrap()
}

/// `state` with every setting on that starts a loop, but for the secret key's, which what is sealed is under.
fn everything_on<S: Stores>(state: AppState<S>) -> AppState<S> {
    let stripe = Arc::new(FakeStripe::default());
    state
        .with_stripe(stripe, "whsec_a_made_up_secret_for_tests_0", PLAN_PRICE)
        .with_mailer(MemoryMailer::default())
        .with_github_app(FakeGitHubApp::default(), MemoryInstallations::default())
        .with_analytics(RecordingAnalytics::default())
        .with_reputation(Arc::new(FakeReputation::default()))
}

/// What is wrong with `rows` as a table, if anything: a pass that looks at nothing, and trips that grow with the projects
/// or the teams while no issue is named.
fn ill_kept(rows: &[Row]) -> Vec<String> {
    let mut wrong = Vec::new();
    for (name, trips, mended_by) in rows {
        let same = trips.iter().all(|one| one == &trips[0]);
        if trips.contains(&0) {
            wrong.push(format!("{name}: a pass of 0 trips looked at nothing, and is no measure"));
        }
        if !same && mended_by.is_none() {
            wrong.push(format!(
                "{name}: {trips:?} trips. Read it for all projects and teams in one statement, never one for each, or \
                 name the issue that mends it"
            ));
        }
        if same && mended_by.is_some() {
            wrong.push(format!("{name}: its trips are the same for all, so no issue is left to name"));
        }
    }
    wrong
}

/// What is wrong with the loops `started`, if anything: one with no number and no reason, and a row nothing starts.
fn unknown(started: &BTreeSet<&str>) -> Vec<String> {
    let listed = || LOOPS.iter().map(|(name, ..)| *name).chain(UNCOUNTED.iter().map(|(name, _)| *name));
    let mut wrong: Vec<String> = started
        .iter()
        .filter(|name| listed().filter(|one| one == *name).count() != 1)
        .map(|name| {
            format!(
                "the {name} loop is to be in LOOPS, with the trips of one pass, or in UNCOUNTED, with the reason it \
                 needs no number, and not in both"
            )
        })
        .collect();
    wrong.extend(
        listed().filter(|name| !started.contains(name)).map(|name| format!("nothing starts a {name} loop")),
    );
    wrong
}

/// Every loop a control plane starts with every setting on, asked of the loops themselves.
async fn started() -> BTreeSet<&'static str> {
    let config = Config::from_env(|key| match key {
        "WEFT_TOKEN" => Some("made-up-".repeat(8)),
        "WEFT_PUBLIC_URL" => Some("https://cp.weft.test".to_owned()),
        _ => None,
    })
    .unwrap();
    let changes = Changes::shared(MemoryChangeFeed::default()).await.unwrap();
    let state = crate::http::tests::state().with_secret_keys(switched()).with_changes(changes);
    let state = everything_on(state);
    let mut loops = Loops::of(&state, HttpProbe::new().unwrap());
    crate::telemetry::start(&state, crate::telemetry::subscriber().1, &mut loops);
    let mut names = BTreeSet::new();
    // Nobody listens there: a provider asked by a loop that gets its turn refuses the connection.
    let nowhere = "http://127.0.0.1:1";
    for publisher in [
        vec![("WEFT_DNS_LISTEN", "127.0.0.1:0")],
        vec![("WEFT_CLOUDFLARE_TOKEN", "made-up"), ("WEFT_CLOUDFLARE_API_URL", nowhere)],
        vec![
            ("WEFT_ROUTE53_ACCESS_KEY_ID", "made-up"),
            ("WEFT_ROUTE53_SECRET_ACCESS_KEY", "made-up"),
            ("WEFT_ROUTE53_API_URL", nowhere),
        ],
        vec![("WEFT_DIGITALOCEAN_DNS_TOKEN", "made-up"), ("WEFT_DIGITALOCEAN_DNS_API_URL", nowhere)],
    ] {
        let env = |key: &str| publisher.iter().find(|(set, _)| *set == key).map(|(_, to)| (*to).to_owned());
        let mut publishing = Loops::default();
        let answering =
            crate::names_publish::publish_names(&state, &config, env, &mut publishing).await.unwrap();
        assert!(!publishing.names().is_empty(), "{publisher:?} publishes nothing");
        names.extend(publishing.names().into_iter().chain(answering.names()));
    }
    names.extend(loops.names());
    names
}

#[tokio::test]
async fn every_loop_that_is_started_has_a_number_or_a_reason_for_none() {
    let wrong = unknown(&started().await);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn a_loop_nobody_counted_is_named() {
    let mut loops = Loops::default();
    loops.start("previews' gardener", std::future::pending());
    let mut started = started().await;
    started.extend(loops.names());
    let wrong = unknown(&started);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].starts_with("the previews' gardener loop is to be in LOOPS"), "{wrong:?}");
}

#[test]
fn a_loop_that_grows_with_projects_or_teams_names_the_issue_that_mends_it() {
    assert_eq!(ill_kept(LOOPS), [""; 0]);
}

#[test]
fn a_row_that_differs_with_no_issue_or_looks_at_nothing_is_refused() {
    for (trips, issue, said) in [
        ([3, 101, 3], None, "never one for each"),
        ([31, 31, 151], None, "never one for each"),
        ([0, 0, 0], None, "looked at nothing"),
        ([3, 3, 3], Some(1), "no issue is left to name"),
    ] {
        let wrong = ill_kept(&[("gardener", trips, issue)]);
        assert!(wrong.len() == 1 && wrong[0].contains(said), "{trips:?}: {wrong:?}");
    }
    assert_eq!(ill_kept(&[("one", [3, 3, 3], None), ("two", [3, 101, 11], Some(1))]), [""; 0]);
}
