//! What a team's apps serve, read in one go, against each table read by itself, with rows beside the rest that this
//! release cannot read.

use weft_domain::marketplace::BackupKey;
use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{
    AppStateStore, DeploymentStore, GoneServices, MarketplaceStore, PublishedNameStore, ServerStore,
    StorageStore,
};
use weft_testkit::{heard_on_every_thread, traced_through};

use super::{Gathered, RoutingServices, RoutingServing, read};
use crate::deployments::newest_routed;
use crate::gathered::ids_of_the_team;
use crate::routing_look::tests::{SERVING, SINCE, explained, unread};
use crate::server_list::tests::fill;
use crate::tests::{fresh, run};
use crate::{PgStores, RoutingRead};

/// `a` has a branch built twice, one whose newest build was removed, one built and failed, and one with a build that does
/// not read back; it serves a promoted preview. `b` serves a build whose row does not read back. `bad`, a project whose
/// own row does not read back, has a build and serves it. Of its services `db` has a backup in hand, to the team's own bucket,
/// `cache` a bucket and nothing in hand, `bad` does not read back, and `srv_#a` has two deleted ones to remove, one of an id that is none. `#` is
/// the team's number.
const ROWS: [&str; 8] = [
    "INSERT INTO revisions (id, project, branch, status, created_at, environment, promoted_from, removed_at, removed_by) \
     VALUES ('rev_#old', 'prj_#a', 'fix', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#idea', 'prj_#a', 'idea', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#fix', 'prj_#a', 'fix', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#gone', 'prj_#a', 'idea', 'ready', 1, 'preview', NULL, 2, 'octocat'), \
     ('rev_#failed', 'prj_#a', 'fix', 'failed', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#promoted', 'prj_#a', 'idea', 'ready', 1, 'production', 'rev_#idea', NULL, NULL), \
     ('rev_#main', 'prj_#b', 'main', 'ready', 1, 'production', NULL, NULL, NULL), \
     ('rev_#unread', 'prj_#b', 'odd', 'ready', 1, 'production', 'bad #', NULL, NULL), \
     ('bad #', 'prj_#b', 'odd', 'ready', 1, 'preview', NULL, NULL, NULL), \
     ('rev_#wiki', 'prj_#bad', 'main', 'ready', 1, 'production', NULL, NULL, NULL)",
    "INSERT INTO aliases (project, current, previous, keep, version) VALUES \
     ('prj_#a', 'rev_#promoted', '{}', 3, 1), ('prj_#b', 'rev_#unread', '{}', 3, 1), \
     ('prj_#bad', 'bad #', '{}', 3, 1)",
    "INSERT INTO published_names (name, team, addresses) VALUES ('shop-#.weft.app', 'team_#', '{95.217.0.1}'), \
     ('Docs-#.weft.app', 'team_#', '{95.217.0.1,2001:db8::1}'), ('bad-#.weft.app', 'team_#', '{nowhere}')",
    "INSERT INTO marketplace_services (id, team, name, template, status, server, image, memory_mb, port, work, \
     work_backup, work_until, sealed_password, created_at) VALUES \
     ('svc_#db', 'team_#', 'db', 'neon', 'backing_up', 'srv_#a', 'postgres:16', 512, 5432, 'wrk_#', 'bak_#', 9, 'pw', 1), \
     ('svc_#cache', 'team_#', 'cache', 'neon', 'running', 'srv_#b', NULL, NULL, 5433, NULL, NULL, NULL, 'pw', 2), \
     ('svc_#bad', 'team_#', 'odd', 'neon', 'asleep', 'srv_#a', NULL, NULL, NULL, NULL, NULL, NULL, 'pw', 3)",
    "INSERT INTO marketplace_links (service, project, target) VALUES ('svc_#db', 'prj_#a', 'production'), \
     ('svc_#db', 'prj_#a', 'preview'), ('svc_#cache', 'prj_#b', 'bad')",
    "INSERT INTO marketplace_gone (service, team, server) VALUES ('svc_#old', 'team_#', 'srv_#a'), \
     ('bad #', 'team_#', 'srv_#a')",
    "INSERT INTO marketplace_backup_config (service, team, endpoint, region, bucket, access_key, sealed_secret, \
     connected_at) VALUES ('svc_#db', 'team_#', 'https://s3.example.com', 'auto', 'backups', '', '', 7), \
     ('svc_#cache', 'team_#', 'https://s3.example.com', 'auto', 'backups', 'AKIA', 'secret', 8)",
    "INSERT INTO storage_connections (team, endpoint, region, bucket, prefix, access_key, sealed_secret, connected_at) \
     VALUES ('team_#', 'https://s3.example.com', 'auto', 'backups', '', 'AKIA', 'secret', 6)",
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

/// What the statement gathers of `team`, before it is read.
async fn asked(stores: &PgStores, team: &TeamId) -> Gathered {
    let asked = sqlx::query_as(SERVING).bind(team.as_str()).bind(5_i64);
    asked.fetch_one(&stores.pool).await.unwrap()
}

/// What each table's own read says of `team`, put together as the one statement does.
async fn one_by_one(stores: &PgStores, team: &TeamId, projects: &[ProjectId]) -> RoutingServing {
    RoutingServing {
        routed: stores.routed(projects).await.unwrap(),
        names: stores.published_names_of(team).await.unwrap(),
        words: AppStateStore::read(stores, team, SINCE.words).await.unwrap(),
        services: services(stores, team).await,
    }
}

/// The same of its services, without the passwords their own read has.
async fn services(stores: &PgStores, team: &TeamId) -> RoutingServices {
    let mut said = RoutingServices { services: stores.of_team(team).await.unwrap(), ..Default::default() };
    for service in &mut said.services {
        assert!(!service.sealed_password.is_empty());
        service.sealed_password.clear();
        if service.work.is_some() {
            let config = stores.backup_config(team, &service.id).await.unwrap().unwrap();
            assert_eq!(config.key, BackupKey::Teams);
            let teams = StorageStore::connection(stores, team).await.unwrap().map(|its| its.connected_at);
            said.buckets.push((service.id.clone(), config.connected_at, teams));
        }
    }
    for server in ServerStore::list(stores, team).await.unwrap() {
        let gone = stores.to_remove(team, &server.id).await.unwrap();
        said.gone.extend(gone.into_iter().map(|service| (service, server.id.clone())));
    }
    said
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone_and_says_the_rows_it_leaves_out() {
    heard_on_every_thread();
    run(async {
        let (stores, team) = two_teams().await;
        let (all, said) = traced_through(stores.routing_read(&team, SINCE)).await;
        let RoutingRead { places, serving, .. } = all.unwrap();
        let asked: Vec<ProjectId> = places.projects.into_iter().map(|project| project.id).collect();
        let shown = format!("{serving:?}");
        // Every id and name of the other team has its number. `wiki` is of a project that does not read back.
        for no in ["bad", "wiki", "team_2", "prj_2", "srv_2", "RevisionId(\"rev_2", "svc_2", "-2.weft.app"] {
            assert!(!shown.contains(no), "{no}: {shown}");
        }
        let routed: Vec<_> = serving
            .routed
            .iter()
            .map(|of| {
                let ready: Vec<_> = of.ready.iter().map(|build| build.id.as_str()).collect();
                (of.project.as_str(), of.production.as_ref().map(|id| id.as_str()), ready)
            })
            .collect();
        // A production whose build does not read back is served all the same.
        let expected = [
            ("prj_1b", Some("rev_1unread"), vec!["rev_1main"]),
            ("prj_1a", Some("rev_1promoted"), vec!["rev_1fix", "rev_1idea"]),
        ];
        assert_eq!(routed, expected, "as the projects are, each one's newest first");
        let names: Vec<_> = serving.names.iter().map(|n| (n.name.as_str(), n.addresses.len())).collect();
        assert_eq!(names, [("Docs-1.weft.app", 2), ("shop-1.weft.app", 1)]);
        let words: Vec<_> = serving.words.iter().map(|w| (w.server.as_str(), w.apps.len())).collect();
        assert_eq!(words, [("srv_1a", 2), ("srv_1b", 0)], "no word as old as srv_1old's");
        let services: Vec<_> =
            serving.services.services.iter().map(|s| (s.id.as_str(), s.links.len())).collect();
        assert_eq!(services, [("svc_1cache", 0), ("svc_1db", 2)]);
        assert_eq!(serving.services.gone.len(), 1, "{serving:?}");
        let [(_, configured, teams)] = serving.services.buckets[..] else { panic!("{serving:?}") };
        assert_eq!((configured, teams), (Timestamp::from_millis(7), Some(Timestamp::from_millis(6))));
        let read = [
            "aliases",
            "app_state_words",
            "app_states",
            "marketplace",
            "marketplace_gone",
            "published_names",
            "revisions",
        ];
        assert_eq!(unread(&said, &read), read, "{said:?}");
        assert_eq!(serving, one_by_one(&stores, &team, &asked).await);
    });
}

/// A team's words may be thousands of rows, and only where an app spreads does its table say what runs where.
#[test]
fn a_team_with_no_spread_gets_no_word_back() {
    run(async {
        let (stores, team) = two_teams().await;
        sqlx::query("DELETE FROM spreads WHERE team = 'team_1'").execute(&stores.pool).await.unwrap();
        let said = AppStateStore::read(&stores, &team, SINCE.words).await.unwrap();
        assert_eq!(said.len(), 2, "its servers have said something");
        assert_eq!(asked(&stores, &team).await.2, None, "none leaves the database");
        let serving = stores.routing_read(&team, SINCE).await.unwrap().serving;
        assert_eq!((serving.words.len(), serving.routed[1].ready.len()), (0, 2));
        let theirs = stores.routing_read(&TeamId::parse("team_2").unwrap(), SINCE).await.unwrap().serving;
        assert_eq!(theirs.words.len(), 2, "the other team has its spread");
    });
}

#[test]
fn a_team_with_nothing_is_read_as_nothing() {
    run(async {
        let (stores, _) = two_teams().await;
        let nobody = TeamId::parse("team_3").unwrap();
        let serving = stores.routing_read(&nobody, SINCE).await.unwrap().serving;
        assert_eq!((serving.routed, serving.names, serving.words), (Vec::new(), Vec::new(), Vec::new()));
        assert_eq!(serving.services, RoutingServices::default());
        // Asked about another team's project, it has none of its builds: the statement asks by team.
        let theirs = read(&[ProjectId::parse("prj_1a").unwrap()], &asked(&stores, &nobody).await).unwrap();
        assert_eq!((theirs.routed[0].production.as_ref(), theirs.routed[0].ready.len()), (None, 0));
    });
}

/// Every table is read by the team, or by the ids of what was read by it.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))";
    let joined = "app_state_words w LEFT JOIN app_states s ON s.server = w.server WHERE w.team = $1";
    let with_work = " AND service = ANY (ARRAY(SELECT id FROM marketplace_services WHERE team = $1 AND work IS NOT NULL))";
    let newest = newest_routed!(ids_of_the_team!());
    assert!(SERVING.contains(newest), "{SERVING}");
    let asked = SERVING
        .replace(newest, "revisions WHERE team = $1")
        .replace(own, "team = $1")
        .replace("service = ANY (ARRAY(SELECT id FROM marketplace_services WHERE team = $1))", "team = $1")
        .replace(" AND server = ANY (ARRAY(SELECT id FROM servers WHERE team = $1))", "")
        .replace(with_work, "")
        .replace(joined, "words WHERE team = $1");
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 10, "{tables:#?}");
    for table in tables {
        assert!(table.contains(" WHERE team = $1"), "{table}");
    }
    assert!(!SERVING.contains(';') && SERVING.starts_with("SELECT "), "one statement: {SERVING}");
}

/// Neither a service's password nor what opens the bucket of its backups.
#[test]
fn no_password_or_key_of_a_service_leaves_the_database() {
    for hidden in ["sealed", "password", "access_key", "secret"] {
        assert!(!SERVING.contains(hidden), "{hidden}");
    }
}

#[test]
fn every_table_is_read_by_an_index() {
    run(async {
        let (stores, ()) = fresh().await;
        let plan = explained(&stores).await;
        let read = [
            "revisions_routed_by_branch",
            "aliases_pkey",
            "app_state_words_team",
            "published_names_pkey",
            "marketplace_services_by_team",
            "marketplace_links_pkey",
            "marketplace_gone_by_server",
            "marketplace_backup_config_pkey",
            "storage_connections_pkey",
        ];
        for index in read {
            assert!(plan.iter().any(|line| line.contains(index)), "{index}: {plan:#?}");
        }
    });
}
