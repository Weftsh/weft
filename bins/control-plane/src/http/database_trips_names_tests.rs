//! What a pass over the names in DNS does where what it reads for every team at once cannot be read, or holds a row of one
//! team that does not read back: a list leaves that row out, and no name is to move for it.

use std::net::IpAddr;

use weft_adapter_fakes::MemoryDns;
use weft_domain::Zone;
use weft_ports::Dns as _;

use super::relay::{new_database, run};
use super::teams;
use crate::names::publish_once;
use crate::state::{AppState, Postgres};

async fn published(dns: &MemoryDns) -> Zone {
    dns.listed().await.unwrap().names
}

/// Fails while `broken`, and leaves every name where it was; goes on once `mended`.
async fn holds(state: &AppState<Postgres>, dns: &MemoryDns, url: &str, [broken, mended]: [&str; 2]) {
    let before = published(dns).await;
    run(url, broken).await;
    let pass = publish_once(state, dns, true).await;
    assert!(pass.is_err(), "{broken}: {pass:?}");
    assert_eq!(published(dns).await, before, "{broken}");
    run(url, mended).await;
    publish_once(state, dns, true).await.unwrap();
    assert_eq!(published(dns).await, before, "{mended}");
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
        holds(&state, &dns, &url, [&there[0], &there[1]]).await;
    }
    // A later release's word, after an operator went back.
    let cloud = ["UPDATE edges SET cloud = 'the-moon'", "UPDATE edges SET cloud = 'hetzner'"];
    holds(&state, &dns, &url, cloud).await;
    let serves = [
        "UPDATE aliases SET current = '?' || current WHERE current IS NOT NULL",
        "UPDATE aliases SET current = substr(current, 2) WHERE current IS NOT NULL",
    ];
    holds(&state, &dns, &url, serves).await;
}
