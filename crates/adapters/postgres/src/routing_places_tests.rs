//! Where a team's apps are, read in one go, against each table read by itself, with rows beside the rest that this
//! release cannot read.

use weft_domain::{ProjectId, ServerId, TeamId};
use weft_ports::{
    AbuseStore, CloudStore, DomainStore, EdgeStore, FigureStore, MoveStore, ProjectStore, ServerStore,
    SpreadStore,
};
use weft_testkit::{heard_on_every_thread, traced_through};

use super::{PLACES, RoutingPlaces};
use crate::PgStores;
use crate::server_list::tests::fill;
use crate::tests::{fresh, run};

/// What a team's servers hold beside what `servers.list` shows: `a` runs a deploy with the say over its memory, and
/// half of who has it over the previews is lost; `b` was taken down; and the edge has a standby. `#` is the team's
/// number.
const ROWS: [&str; 5] = [
    "UPDATE placements SET say_deploy = 'rev_#a', say_made_at = 1, say_memory_mb = 128 \
     WHERE project = 'prj_#a' AND environment = 'production'",
    "UPDATE placements SET say_deploy = 'bad #', say_made_at = 1, say_memory_mb = 128 \
     WHERE project = 'prj_#a' AND environment = 'preview'",
    "INSERT INTO takedowns (project, down, cleared, taken_by, reason, taken_at) VALUES \
     ('prj_#b', true, false, 'operator', 'a \"why\"', 3), ('prj_#a', false, true, 'operator', 'put back', 4)",
    "INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) VALUES \
     ('team_#', 'prj_#b', 'srv_#b', 512, 'leaving', 2)",
    "INSERT INTO edges (team, cloud, address_id, address, holder, standby, revision, since, routes) VALUES \
     ('team_#', 'hetzner', '4711', '203.0.113.9', 'srv_#a', 'srv_#b', 1, 1, '{srv_#a,srv_#b}')",
];

async fn two_teams() -> (PgStores, TeamId) {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        fill(&stores, number).await;
        for rows in ROWS {
            // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
            let statement = sqlx::AssertSqlSafe(rows.replace('#', number));
            assert!(
                sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected() > 0,
                "{rows}"
            );
        }
    }
    (stores, TeamId::parse("team_1").unwrap())
}

/// What each table's own read says of `team`, put together as the one statement does.
async fn one_by_one(stores: &PgStores, team: &TeamId) -> RoutingPlaces {
    let servers = ServerStore::list(stores, team).await.unwrap();
    let from: Vec<ServerId> =
        servers.iter().filter(|s| s.standing.as_str() != "retired").map(|s| s.id.clone()).collect();
    // The rows of the project nobody can read are asked for as well: the statement reads them, and no table has them.
    let prefix = team.as_str().replace("team_", "prj_");
    let ids = ["a", "b", "bad"].map(|id| ProjectId::parse(&format!("{prefix}{id}")).unwrap());
    RoutingPlaces {
        projects: ProjectStore::list(stores, team).await.unwrap(),
        takedowns: stores.taken_down_of(&ids).await.unwrap(),
        domains: DomainStore::of_projects(stores, &ids).await.unwrap(),
        says: stores.says_of(&ids).await.unwrap(),
        placements: stores.placements_of(&ids).await.unwrap(),
        spreads: stores.spreads_of(&ids).await.unwrap(),
        moving: stores.moving_in(team).await.unwrap(),
        last_off: stores.last_off(&from, &ids[..1]).await.unwrap(),
        servers,
        edge: stores.edge(team).await.unwrap(),
        made: CloudStore::servers(stores, team).await.unwrap(),
    }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone_and_says_the_rows_it_leaves_out() {
    heard_on_every_thread();
    run(async {
        let (stores, team) = two_teams().await;
        let (places, said) = traced_through(stores.routing_places(&team)).await;
        let places = places.unwrap();
        let shown = format!("{places:?}");
        assert!(!shown.contains("bad"), "{shown}");
        // Every id and name of the other team has its number.
        for theirs in ["team_2", "prj_2", "srv_2", "mov_2", "rev_2", "a2.example"] {
            assert!(!shown.contains(theirs), "{theirs}: {shown}");
        }
        let RoutingPlaces { projects, takedowns, domains, says, placements, spreads, .. } = &places;
        let sizes = [projects.len(), takedowns.len(), domains.len(), says.len()];
        assert_eq!((sizes, placements.len(), spreads.len()), ([2, 1, 1, 1], 2, 2), "{shown}");
        let RoutingPlaces { moving, last_off, servers, edge, .. } = &places;
        assert_eq!([moving.len(), last_off.len(), servers.len()], [1, 1, 3], "{shown}");
        assert!(
            edge.as_ref().is_some_and(|edge| edge.standby.is_some() && edge.routes.len() == 2),
            "{shown}"
        );
        let mut tables: Vec<&str> =
            said.iter().filter_map(|s| s.fields.get("error")?.split('`').nth(1)).collect();
        tables.sort_unstable();
        tables.dedup();
        let read = ["cloud_servers", "domains", "moves", "placements", "projects", "servers", "spreads"];
        assert_eq!(tables, read, "{said:?}");
        assert_eq!(places, one_by_one(&stores, &team).await);
    });
}

/// The code against `specs/tla/SpreadTable.tla`: a failover makes a spread's server the home in one transaction, and a
/// table made of a read of placements before it and of spreads after it names the app on neither
/// (`SpreadTableMC.must-fail-placements.cfg`). One statement sees the store at one moment.
#[test]
fn spreads_placements_and_moves_come_from_the_one_statement() {
    assert!(!PLACES.contains(';') && PLACES.starts_with("SELECT "), "one statement: {PLACES}");
    for table in ["spreads", "placements", "moves"] {
        assert!(PLACES.contains(&format!(" FROM {table} WHERE ")), "{table}: {PLACES}");
    }
}

/// An edge server is told of what was made for the team, as `CloudStore::servers` has it: left out for its account, one
/// would lose its part in the edge.
#[test]
fn a_server_made_in_an_account_that_does_not_read_back_is_read_all_the_same() {
    run(async {
        let (stores, team) = two_teams().await;
        let accounts = CloudStore::accounts(&stores, &team).await.unwrap();
        assert!(accounts.iter().all(|account| account.kind.as_str() != "digitalocean"), "{accounts:?}");
        let made = stores.routing_places(&team).await.unwrap().made;
        let ids: Vec<_> = made.iter().map(|made| made.id.as_str()).collect();
        assert_eq!(ids, ["srv_1new", "srv_1other", "srv_1there"]);
    });
}

/// Read as no edge, its servers would drop the address.
#[test]
fn an_edge_that_does_not_read_back_fails_it_all() {
    run(async {
        let (stores, team) = two_teams().await;
        sqlx::query("UPDATE edges SET address = 'nowhere' WHERE team = 'team_1'")
            .execute(&stores.pool)
            .await
            .unwrap();
        let said = stores.routing_places(&team).await.unwrap_err().to_string();
        assert!(said.contains("edges"), "{said}");
        assert!(stores.routing_places(&TeamId::parse("team_2").unwrap()).await.is_ok(), "the other team's");
    });
}

#[test]
fn a_team_with_nothing_is_read_as_nothing() {
    run(async {
        let (stores, _) = two_teams().await;
        let nobody = TeamId::parse("team_3").unwrap();
        let places = stores.routing_places(&nobody).await.unwrap();
        assert_eq!(places, one_by_one(&stores, &nobody).await);
        assert_eq!((places.projects, places.servers, places.edge), (Vec::new(), Vec::new(), None));
    });
}

/// Every table is read by the team, or by the ids of what was read by it, and nothing of a secret is asked for.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))";
    let pinned = "project = ANY (ARRAY(SELECT project FROM domains WHERE team = $1))";
    let asked = PLACES.replace(own, "team = $1").replace(pinned, "team = $1");
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 12, "{tables:#?}");
    for table in tables {
        assert!(table.contains("team = $1"), "{table}");
    }
    assert!(!PLACES.contains("sealed") && !PLACES.contains("token"), "{PLACES}");
}

#[test]
fn every_table_is_read_by_an_index() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut asked = stores.pool.pool().acquire().await.unwrap();
        // An empty table is read whole: that says nothing of what a full one does.
        sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
        // nosemgrep: sql-built-at-run-time -- this module's own statement, explained
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {PLACES}"));
        let plan: Vec<String> = sqlx::query_scalar(explained)
            .bind("team_1")
            .bind("production")
            .bind("retired")
            .fetch_all(&mut *asked)
            .await
            .unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
        for index in ["servers_by_team", "cloud_servers_by_team", "moves_in_flight", "domains_by_project"] {
            assert!(plan.iter().any(|line| line.contains(index)), "{index}: {plan:#?}");
        }
    });
}
