//! The list read in one go against each table read by itself, with rows beside the rest that this release cannot read.

use weft_domain::{Project, ProjectId, ServerId, ShownConnection, TeamId, Timestamp};
use weft_ports::{
    AppStateStore, CloudStore, DomainStore, HygieneStore, MoveStore, ProjectStore, ServerStore, SpreadStore,
};
use weft_testkit::project_store::project;
use weft_testkit::{heard_on_every_thread, traced_through};

use super::{LIST, MADE, ServerList};
use crate::PgStores;
use crate::tests::{fresh, run};

const SINCE: Timestamp = Timestamp::from_millis(5);

/// For each table, a row that reads back and one, its name ending in `bad`, that does not. `#` is the team's number.
const ROWS: [&str; 12] = [
    "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, standing, memory_mb, cpus, address, router_key, \
     router_key_held, router_key_since, bucket_away_since, bucket_away_why, sends_lines) VALUES \
     ('srv_#a', 'team_#', '0.1.0', 1, 9, 'active', 4096, 2, '203.0.113.1', 'ed25519:aa', 'ed25519:aa', 3, 4, 'a \"why\"', true), \
     ('srv_#b', 'team_#', '0.1.0', 1, 9, 'draining', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, false), \
     ('srv_#gone', 'team_#', '0.1.0', 1, 9, 'retired', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, true), \
     ('srv_#bad', 'team_#', '0.1.0', 1, 9, 'asleep', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, false)",
    "UPDATE projects SET repo = 'not a repository' WHERE id = 'prj_#bad'",
    "INSERT INTO placements VALUES ('prj_#a', 'production', 'srv_#b', 512, 1), ('prj_#a', 'preview', 'srv_#a', 256, 1), \
     ('prj_#bad', 'production', 'srv_#a', -1, 1)",
    "INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) VALUES \
     ('team_#', 'prj_#a', 'srv_#a', 512, 'serving', 1), ('team_#', 'prj_#bad', 'srv_#a', 512, 'resting', 1)",
    "INSERT INTO domains VALUES ('a#.example', 'prj_#a'), ('bad #', 'prj_#a')",
    "INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, booked_at, \
     changed_at, why) VALUES \
     ('mov_#old', 'team_#', 'prj_#a', 'production', 'srv_#a', 'srv_#b', 512, 'cancelled', 'drain', 1, 1, 'why'), \
     ('mov_#new', 'team_#', 'prj_#a', 'production', 'srv_#a', 'srv_#b', 512, 'done', 'drain', 2, 2, NULL), \
     ('mov_#gone', 'team_#', 'prj_#a', 'production', 'srv_#gone', 'srv_#a', 512, 'done', 'drain', 1, 1, NULL), \
     ('mov_#now', 'team_#', 'prj_#a', 'preview', 'srv_#a', 'srv_#b', 256, 'booked', 'drain', 3, 3, NULL), \
     ('mov_#bad', 'team_#', 'prj_#bad', 'production', 'srv_#a', 'srv_#b', 512, 'booked', 'whim', 3, 3, NULL)",
    "INSERT INTO server_connections (id, team, host, ssh_user, port, public_key, sealed_key, host_key, created_at, \
     keep_key, key_mark) VALUES \
     ('srv_#held', 'team_#', 'held.example', 'root', 22, 'ssh-ed25519 AAAA', 'sealed', 'ssh-ed25519 BBBB', 1, true, 0), \
     ('srv_#lost', 'team_#', 'lost.example', 'deploy', 2222, NULL, NULL, NULL, 1, false, 7), \
     ('srv_#halfbad', 'team_#', 'half.example', 'root', 22, 'ssh-ed25519 AAAA', NULL, NULL, 1, true, 0), \
     ('srv_#otherbad', 'team_#', 'other.example', 'root', 22, NULL, 'sealed', NULL, 1, true, 0), \
     ('srv_#markbad', 'team_#', 'mark.example', 'root', 22, NULL, NULL, NULL, 1, true, -1)",
    "INSERT INTO app_state_words (server, team, at, tls) VALUES ('srv_#a', 'team_#', 9, 'not JSON'), \
     ('srv_#b', 'team_#', 9, '{}'), ('srv_#old', 'team_#', 4, '{}'), ('srv #bad', 'team_#', 9, '{}')",
    "INSERT INTO app_states (server, project, revision, awake, last_visit, stands_in_for, stands_in_failed) VALUES \
     ('srv_#a', 'prj_#a', 'rev_1', 'running', 7, 'rev_2', 'it stopped'), ('srv_#a', 'prj_#a', 'rev_2', 'frozen', NULL, \
     NULL, NULL), ('srv_#a', 'prj_#bad', 'rev_1', 'dreaming', NULL, NULL, NULL)",
    "INSERT INTO server_hygiene (server, team, at, body) VALUES ('srv_#a', 'team_#', 9, \
     '{\"reboot_required\": true, \"version_drift\": false, \"unattended_upgrades\": \"active\"}'), \
     ('srv_#old', 'team_#', 4, '{\"reboot_required\": true, \"version_drift\": false, \"unattended_upgrades\": \"active\"}'), \
     ('srv_#bad', 'team_#', 9, '{}')",
    "INSERT INTO team_cloud_accounts (team, provider, region, max_servers, sealed_token, created_at, scaling) VALUES \
     ('team_#', 'hetzner', 'fra1', 2, 'sealed', 1, 'on'), ('team_#', 'digitalocean', 'fra1', 2, 'sealed', 1, 'bad')",
    "INSERT INTO cloud_servers (id, team, provider, machine, region, created_at) VALUES \
     ('srv_#new', 'team_#', 'hetzner', '', 'fra1', 1), ('srv_#there', 'team_#', 'hetzner', '4711', 'fra1', 1), \
     ('srv_#other', 'team_#', 'digitalocean', '', 'fra1', 1), ('srv_#cloudbad', 'team_#', 'mainframe', '', 'fra1', 1)",
];

/// Two projects that read back and one that does not, and `ROWS`, for the team of this `number`.
pub(crate) async fn fill(stores: &PgStores, number: &str) {
    for (id, name) in [("a", "shop"), ("b", "docs"), ("bad", "wiki")] {
        let made: Project = project(&format!("prj_{number}{id}"), &format!("team_{number}"), name);
        ProjectStore::create(stores, made).await.unwrap();
    }
    for rows in ROWS {
        // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
        let statement = sqlx::AssertSqlSafe(rows.replace('#', number));
        assert!(sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected() > 0, "{rows}");
    }
}

/// What each table's own read says of `team`, put together as the list is.
async fn one_by_one(stores: &PgStores, team: &TeamId) -> ServerList {
    let servers = ServerStore::list(stores, team).await.unwrap();
    let from: Vec<ServerId> =
        servers.iter().filter(|s| s.standing.as_str() != "retired").map(|s| s.id.clone()).collect();
    // The rows of the project nobody can read are asked for as well: the list reads them, and nothing shows them.
    let prefix = team.as_str().replace("team_", "prj_");
    let ids = ["a", "b", "bad"].map(|id| ProjectId::parse(&format!("{prefix}{id}")).unwrap());
    let connections = stores.connections(team).await.unwrap();
    ServerList {
        projects: ProjectStore::list(stores, team).await.unwrap(),
        placements: stores.placements_of(&ids).await.unwrap(),
        spreads: stores.spreads_of(&ids).await.unwrap(),
        domains: DomainStore::of_projects(stores, &ids).await.unwrap(),
        last_off: stores.last_off(&from, &ids[..1]).await.unwrap(),
        moving: stores.moving_in(team).await.unwrap(),
        connections: connections.into_iter().map(ShownConnection::from).collect(),
        words: AppStateStore::read(stores, team, SINCE).await.unwrap(),
        hygiene: HygieneStore::read(stores, team, SINCE).await.unwrap(),
        sending: stores.sending_lines(team).await.unwrap(),
        servers,
    }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone_and_says_the_rows_it_leaves_out() {
    heard_on_every_thread();
    run(async {
        let (stores, ()) = fresh().await;
        for number in ["1", "2"] {
            fill(&stores, number).await;
        }
        let team = TeamId::parse("team_1").unwrap();
        let (list, said) = traced_through(stores.server_list(&team, SINCE, SINCE)).await;
        let list = list.unwrap();
        assert!(!format!("{list:?}").contains("bad"), "{list:?}");
        let ServerList { servers, projects, placements, spreads, domains, .. } = &list;
        let sizes = [servers.len(), projects.len(), placements.len(), spreads.len(), domains.len()];
        assert_eq!(sizes, [3, 2, 2, 1, 1], "{list:?}");
        let ServerList { last_off, moving, connections, words, hygiene, .. } = &list;
        let sizes = [last_off.len(), moving.len(), connections.len(), words.len(), hygiene.len()];
        assert_eq!(sizes, [1, 1, 2, 2, 1], "{list:?}");
        let sending: Vec<&str> = list.sending.iter().map(ServerId::as_str).collect();
        assert_eq!(
            sending,
            ["srv_1a"],
            "neither one switched off nor one that is retired, whatever its row says"
        );
        let mut tables: Vec<&str> =
            said.iter().filter_map(|s| s.fields.get("error")?.split('`').nth(1)).collect();
        tables.sort_unstable();
        let read = ["app_state_words", "app_states", "domains", "moves", "placements", "projects"];
        assert_eq!(tables[..6], read, "{said:?}");
        assert_eq!(tables[6..], ["server_connections", "server_hygiene", "servers", "spreads"], "{said:?}");
        assert_eq!(list, one_by_one(&stores, &team).await);
    });
}

#[test]
fn reads_the_servers_made_in_the_accounts_that_read_back() {
    run(async {
        let (stores, ()) = fresh().await;
        for number in ["1", "2"] {
            fill(&stores, number).await;
        }
        let team = TeamId::parse("team_1").unwrap();
        let mut one_by_one = CloudStore::servers(&stores, &team).await.unwrap();
        let accounts = CloudStore::accounts(&stores, &team).await.unwrap();
        one_by_one.retain(|made| accounts.iter().any(|account| account.kind == made.kind));
        let made = stores.made_in_clouds(&team).await.unwrap();
        assert_eq!(made.iter().map(|made| made.id.as_str()).collect::<Vec<_>>(), ["srv_1new", "srv_1there"]);
        assert_eq!(made, one_by_one);
    });
}

#[test]
fn a_team_with_nothing_is_read_as_nothing() {
    run(async {
        let (stores, ()) = fresh().await;
        fill(&stores, "1").await;
        let nobody = TeamId::parse("team_3").unwrap();
        let list = stores.server_list(&nobody, SINCE, SINCE).await.unwrap();
        assert_eq!(list, one_by_one(&stores, &nobody).await);
        assert_eq!((list.servers, stores.made_in_clouds(&nobody).await.unwrap()), (Vec::new(), Vec::new()));
    });
}

/// Whether there is a sealed key is all that is asked of it.
#[test]
fn no_sealed_key_or_token_leaves_the_database() {
    let asked = LIST.replacen("sealed_key IS NOT NULL", "", 1);
    for hidden in ["sealed", "host_key", "*"] {
        assert!(!asked.contains(hidden) && !MADE.contains(hidden), "{hidden}");
    }
}
