//! How many times each call the dashboard makes goes to the database and waits for it, held to a number each. The hosted
//! control plane's database is not next door: a trip is what a page waits for, and one more in a loop over a team's
//! projects is a page that gets slower with every project. Nobody sees that beside a local database, so it is counted
//! here, over the real router and a real Postgres, by a relay between them (`relay`).

#[path = "database_trips_agents_tests.rs"]
mod agents;
#[path = "database_trips_autoscaler_places_tests.rs"]
mod autoscaler_places;
#[path = "database_trips_claim_news_tests.rs"]
mod claim_news;
#[path = "database_trips_claim_places_tests.rs"]
mod claim_places;
#[path = "database_trips_claims_tests.rs"]
mod claims;
#[path = "database_trips_deliveries_tests.rs"]
mod deliveries;
#[path = "database_trips_demo_tests.rs"]
mod demo;
#[path = "database_trips_given_up_places_tests.rs"]
mod given_up_places;
#[path = "database_trips_gone_builds_places_tests.rs"]
mod gone_builds_places;
#[path = "database_trips_keys_tests.rs"]
mod keys;
#[path = "database_trips_links_tests.rs"]
mod links;
#[path = "database_trips_looks_tests.rs"]
mod looks;
#[path = "database_trips_loops_tests.rs"]
mod loops;
#[path = "database_trips_names_tests.rs"]
mod names;
#[path = "database_trips_pages_tests.rs"]
mod pages;
#[path = "database_trips_projects_tests.rs"]
mod projects;
#[path = "database_trips_read_tests.rs"]
mod read;
#[path = "database_trips_relay_tests.rs"]
mod relay;
#[path = "database_trips_report_places_tests.rs"]
mod report_places;
#[path = "database_trips_routes_tests.rs"]
mod routes;
#[path = "database_trips_servers_tests.rs"]
mod servers;
#[path = "database_trips_sweep_places_tests.rs"]
mod sweep_places;
#[path = "database_trips_tabs_tests.rs"]
mod tabs;
#[path = "database_trips_teams_tests.rs"]
mod teams;
#[path = "database_trips_timing_tests.rs"]
mod timing;
#[path = "database_trips_two_copies_tests.rs"]
mod two_copies;
#[path = "database_trips_uptime_tests.rs"]
mod uptime;
#[path = "database_trips_waits_tests.rs"]
mod waits;
#[path = "database_trips_webhook_places_tests.rs"]
mod webhook_places;
#[path = "database_trips_writes_tests.rs"]
mod writes;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use axum::http::{Method, StatusCode, header};

use self::relay::{Counted, Relay, Trip, new_database};
use super::session_tests::send;

/// Each call with the trips it makes for a team of 1 server, 1 project and 1 marketplace service, and of 50 of each. The one exception is
/// `domains.list` where a server says that a certificate is in trouble (`IN_TROUBLE`).
const CALLS: [(&str, usize, usize); 17] = [
    ("auth.whoami", 1, 1),
    ("servers.list", 3, 3),
    ("projects.list", 2, 2),
    ("clouds.list", 3, 3),
    ("edge.show", 2, 2),
    ("storage.show", 3, 3),
    ("projects.get", 2, 2),
    ("deployments.list", 3, 3),
    ("uptime.get", 3, 3),
    ("domains.list", 3, 3),
    ("env.list", 3, 3),
    ("jobs.list", 3, 3),
    ("metrics.get", 2, 2),
    ("metrics.full", 3, 3),
    ("logs.whole", 3, 3),
    ("app_key.get", 2, 2),
    ("marketplace.list", 2, 2),
];

/// The calls that make their number on a connection just opened too: the pool prepares what they run as it opens one
/// (`crates/adapters/postgres/src/prepared.rs`).
const FRESH: [&str; 5] = ["auth.whoami", "servers.list", "projects.list", "projects.get", "deployments.list"];

/// The most times a call is made before every connection it gets has seen its statements.
const MOST_CALLS: usize = 40;

#[tokio::test]
async fn each_call_of_a_team_of_one_makes_its_number_of_trips() {
    hold("one", 1, |(call, one, _)| (call, one)).await;
}

#[tokio::test]
async fn each_call_of_a_team_of_fifty_makes_its_number_of_trips() {
    hold("fifty", 50, |(call, _, fifty)| (call, fifty)).await;
}

/// What `clouds.list` makes for an account at its limit, whose every app is asked why it stays (decision 0254): as many
/// for a team of 50 projects as for one of 1.
const AT_ITS_LIMIT: usize = 14;

#[tokio::test]
async fn an_account_at_its_limit_says_why_apps_stay_in_as_many_trips_for_fifty_projects_as_for_one() {
    let mut wrong = String::new();
    for size in [1, 50] {
        let database = new_database(&format!("limit_{size}")).await;
        let state = teams::plane(&database).await;
        let jar = teams::two_teams(&state, size).await;
        teams::at_its_limit(&state, size).await;
        let (_, made) = count(&database, &jar, "clouds.list").await;
        wrong.extend(verdict(&format!("clouds.list at the limit of a team of {size}"), AT_ITS_LIMIT, &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// What `metrics.get` makes once a server measured an app's fullest instance: as many as without, though it then asks
/// what is routed.
const MEASURED: usize = 2;

/// What `domains.list` makes where servers say that the certificate of one of the project's domains is in trouble: what
/// the project's routes on them are made of is read too, to believe each only of what it serves (decision 0210). As many
/// for 30 domains as for one, and for two servers as for one.
const IN_TROUBLE: usize = 4;

#[tokio::test]
async fn the_fullest_instance_is_read_in_as_many_trips_for_fifty_projects_as_for_one() {
    let mut wrong = String::new();
    for size in [1, 50] {
        let database = new_database(&format!("fullest_{size}")).await;
        let state = teams::plane(&database).await;
        let jar = teams::two_teams(&state, size).await;
        teams::measured(&state).await;
        let (_, made) = count(&database, &jar, "metrics.get").await;
        wrong.extend(verdict(&format!("metrics.get, measured, of a team of {size}"), MEASURED, &made));
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// The rows of every team grow with each customer: where a team's projects stand is read from its own alone. The
/// statements that read a page in one go, as alone read `spreads`, are held to that beside them in the adapter, table by
/// table.
#[tokio::test]
async fn where_projects_stand_is_read_from_the_rows_of_their_own_team() {
    let database = new_database("own_rows").await;
    let state = teams::plane(&database).await;
    let jar = teams::two_teams(&state, 1).await;
    // `clouds.list` then asks why each app stays, table by table.
    teams::at_its_limit(&state, 1).await;
    let mut read = Vec::new();
    for (call, ..) in CALLS {
        let (_, made) = count(&database, &jar, call).await;
        for trip in &made.trips {
            let Trip::Ran(words) = trip else { continue };
            for table in ["placements", "spreads", "moves", "takedowns"] {
                let Some((_, which)) = words.split_once(&format!(" FROM {table} ")) else { continue };
                let own = which.starts_with("WHERE team = $1") || which.contains("project = ANY($1)");
                assert!(own, "{call} reads every team's {table}: {words}");
                read.push(table);
            }
        }
    }
    for table in ["placements", "moves"] {
        assert!(read.contains(&table), "no call reads {table}: {read:?}");
    }
}

/// Counts every call for a team of `size` and says all that is wrong at once.
async fn hold(name: &str, size: usize, number: fn((&'static str, usize, usize)) -> (&'static str, usize)) {
    let database = new_database(name).await;
    let state = teams::plane(&database).await;
    let jar = teams::two_teams(&state, size).await;
    keys::with_services(&state, size).await;
    let mut wrong = String::new();
    println!("a team of {size}: trips once its connections have seen the statements, and on a fresh one");
    for (call, number) in CALLS.map(number) {
        let (fresh, made) = count(&database, &jar, call).await;
        println!("{call:>17} {:>3} {:>3}   and {} pings", made.trips.len(), fresh.trips.len(), made.pings);
        wrong.extend(verdict(&format!("{call} of a team of {size}"), number, &made));
        if FRESH.contains(&call) {
            wrong.extend(verdict(
                &format!("{call} of a team of {size} on a fresh connection"),
                number,
                &fresh,
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// `count_of`, a call about one project being about `PROJECT`.
async fn count(database: &str, jar: &str, call: &str) -> (Counted, Counted) {
    count_of(database, jar, call, teams::PROJECT).await
}

async fn count_of(database: &str, jar: &str, call: &str, project: &str) -> (Counted, Counted) {
    let op = weft_contracts::OPERATIONS.iter().find(|op| op.id == call).unwrap();
    count_at(database, jar, &op.path.replace("{name}", project), StatusCode::OK).await
}

/// What asking for `path`, which answers with `status`, costs the first time a control plane is asked for it, and once
/// every connection it gets has prepared its statements. Each has a control plane of its own, so none finds what another
/// left.
async fn count_at(database: &str, jar: &str, path: &str, status: StatusCode) -> (Counted, Counted) {
    let relay = Relay::to(database).await;
    let app = super::router(teams::plane(&relay.url).await);
    relay.take();
    let ask = || async {
        let sent = send(&app, Method::GET, path, &[(header::COOKIE, jar)], None).await;
        assert_eq!(sent.status, status, "{path}: {}", String::from_utf8_lossy(&sent.body));
        relay.take()
    };
    let fresh = ask().await;
    for _ in 1..MOST_CALLS {
        let made = ask().await;
        if !made.prepares() {
            return (fresh, made);
        }
    }
    panic!("{path} still prepares a statement after {MOST_CALLS} calls: is its text another each time?");
}

/// What is wrong with `call` making the trips `made` where its number is `number`, if anything.
fn verdict(call: &str, number: usize, made: &Counted) -> Option<String> {
    verdict_in("CALLS", call, ("trips to the database", made.trips.len(), number), made)
}

/// What is wrong with `call` making `count` of `what` where its number in the table named `table` is `number`, if
/// anything, with every trip it `made`.
fn verdict_in(
    table: &str,
    call: &str,
    (what, count, number): (&str, usize, usize),
    made: &Counted,
) -> Option<String> {
    if count == number {
        return None;
    }
    let mut said = format!("\n{call} makes {count} {what}, and its number is {number}.\n");
    if count < number {
        let _ = writeln!(
            said,
            "It got faster: lower its number in {table} to what it makes, so that the gain stays."
        );
    } else {
        let _ = writeln!(
            said,
            "Ask for what it needs in fewer statements (one for all the projects, never one for each), or raise its \
             number in {table} and say in the pull request why it has to wait longer."
        );
    }
    let mut times: BTreeMap<&Trip, usize> = BTreeMap::new();
    for trip in &made.trips {
        *times.entry(trip).or_default() += 1;
    }
    for (trip, times) in times {
        let words = match trip {
            Trip::Ran(words) => words.clone(),
            Trip::Prepared(words) => format!("(prepared) {words}"),
            Trip::Other => "(no statement)".to_owned(),
        };
        let _ = writeln!(said, "{times:>4} x {words}");
    }
    Some(said)
}

fn made(statements: &[&str]) -> Counted {
    Counted { trips: statements.iter().map(|words| Trip::Ran((*words).to_owned())).collect(), pings: 3 }
}

#[test]
fn a_call_above_its_number_is_told_with_both_numbers_and_each_statement() {
    let made = made(&["SELECT id FROM projects", "SELECT 1", "SELECT id FROM projects"]);
    let said = verdict("projects.list of a team of 50", 2, &made).unwrap();
    assert!(
        said.contains("projects.list of a team of 50 makes 3 trips to the database, and its number is 2.")
    );
    assert!(
        said.contains("   2 x SELECT id FROM projects\n") && said.contains("   1 x SELECT 1\n"),
        "{said}"
    );
}

#[test]
fn a_call_below_its_number_is_told_to_lower_it_and_one_at_its_number_nothing() {
    let made = made(&["SELECT 1"]);
    let said = verdict("env.list of a team of 1", 2, &made).unwrap();
    assert!(said.contains("makes 1 trips") && said.contains("lower its number in CALLS"), "{said}");
    assert_eq!(verdict("env.list of a team of 1", 1, &made), None, "pings are in no call's number");
}

#[test]
fn pings_past_their_number_are_told_with_the_table_it_is_in() {
    let said = verdict_in("AGENT_CALLS", "metrics", ("pings", 3, 2), &made(&["SELECT 1"])).unwrap();
    assert!(said.contains("metrics makes 3 pings, and its number is 2."), "{said}");
    assert!(said.contains("number in AGENT_CALLS") && said.contains("   1 x SELECT 1\n"), "{said}");
}
