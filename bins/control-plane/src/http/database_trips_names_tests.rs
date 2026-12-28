//! What a pass over the names in DNS does where what it reads for every team at once cannot be read, which fails it, or
//! holds a row of one team that does not read back: a list leaves that row out, and the names that hang on it are held
//! back. No name moves for either.

use std::collections::BTreeSet;
use std::net::IpAddr;

use weft_adapter_fakes::MemoryDns;
use weft_application::{HeldBack, NamesError, Pass};
use weft_domain::{TeamId, Zone};
use weft_ports::{Dns as _, ProjectStore as _};

use super::relay::{new_database, run};
use super::teams;
use crate::names::publish_once;
use crate::state::{AppState, Postgres};

async fn published(dns: &MemoryDns) -> Zone {
    dns.listed().await.unwrap().names
}

/// Leaves every name where it was while `broken`, and goes on once `mended`. What a pass came to meanwhile.
async fn stays(
    state: &AppState<Postgres>,
    dns: &MemoryDns,
    url: &str,
    [broken, mended]: [&str; 2],
) -> Result<Pass, NamesError> {
    let before = published(dns).await;
    run(url, broken).await;
    let meanwhile = publish_once(state, dns, true).await;
    assert_eq!(published(dns).await, before, "{broken}");
    run(url, mended).await;
    let after = publish_once(state, dns, true).await.unwrap();
    assert_eq!((published(dns).await, after.held.len()), (before, 0), "{mended}");
    meanwhile
}

#[tokio::test]
async fn no_name_moves_while_what_says_where_it_points_does_not_read() {
    let url = new_database("names_unread").await;
    let state = teams::plane(&url).await;
    teams::two_teams(&state, 1).await;
    let edge = "INSERT INTO edges (team, cloud, address_id, address, holder, revision, since) VALUES \
                ('team_octocat', 'hetzner', '1', '198.51.100.9', 'srv_octocat_0', 1, 1)";
    run(&url, edge).await;
    let dns = MemoryDns::default();
    publish_once(&state, &dns, true).await.unwrap();
    let at_the_edge: IpAddr = "198.51.100.9".parse().unwrap();
    let names = published(&dns).await;
    let (ours, theirs): (Vec<_>, Vec<_>) = names.values().partition(|at| at.contains(&at_the_edge));
    assert!(!ours.is_empty() && !theirs.is_empty(), "each team has names, and one an edge: {names:?}");

    for table in ["projects", "takedowns", "servers", "edges", "spreads", "placements", "moves", "revisions"]
    {
        let there =
            [format!("ALTER TABLE {table} RENAME TO away"), format!("ALTER TABLE away RENAME TO {table}")];
        let pass = stays(&state, &dns, &url, [&there[0], &there[1]]).await;
        assert!(pass.is_err(), "{table}: {pass:?}");
    }
    // A later release's word, after an operator went back: the pass goes on, and says whose names it left.
    let held = |pass: Result<Pass, NamesError>| pass.unwrap().held.into_keys().collect::<Vec<_>>();
    let cloud = ["UPDATE edges SET cloud = 'the-moon'", "UPDATE edges SET cloud = 'hetzner'"];
    let left = held(stays(&state, &dns, &url, cloud).await);
    assert_eq!(left, [HeldBack::Edge(TeamId::parse("team_octocat").unwrap())]);
    let serves = [
        "UPDATE aliases SET current = '?' || current WHERE current IS NOT NULL",
        "UPDATE aliases SET current = substr(current, 2) WHERE current IS NOT NULL",
    ];
    let left = held(stays(&state, &dns, &url, serves).await);
    let every: Vec<_> =
        state.projects.all().await.unwrap().into_iter().map(|p| HeldBack::Production(p.id)).collect();
    assert_eq!(BTreeSet::from_iter(left), BTreeSet::from_iter(every));
}
