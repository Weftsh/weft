//! A team's services read in one go against each table read by itself, with rows beside the rest that this release cannot
//! read, and another team with services of the same names.

use weft_domain::marketplace::{MarketplaceService, WORK_LASTS};
use weft_domain::{TeamId, Timestamp};
use weft_ports::{MarketplaceStore, ProjectStore, ServerStore, StorageStore};
use weft_testkit::project_store::project;

use super::{LIST, MarketplaceList};
use crate::PgStores;
use crate::tests::{fresh, run};

/// For each table, rows that read back and one, its name ending in `bad`, that does not. `#` is the team's number.
const ROWS: [&str; 6] = [
    "UPDATE projects SET repo = 'not a repository' WHERE id = 'prj_#bad'",
    "INSERT INTO marketplace_services (id, team, name, template, status, server, port, work, work_backup, work_until, \
     sealed_password, detail, created_at) VALUES \
     ('svc_#db', 'team_#', 'shop-db', 'neon', 'running', 'srv_#a', 5432, NULL, NULL, NULL, 'pw', NULL, 1), \
     ('svc_#over', 'team_#', 'over', 'neon', 'restoring', 'srv_#a', 5433, 'wrk_#', 'bak_#', 9, 'pw', NULL, 2), \
     ('svc_#busy', 'team_#', 'busy', 'neon', 'backing_up', 'srv_#a', 5434, 'wrk_#b', 'bak_#b', 11, 'pw', NULL, 2), \
     ('svc_#cache', 'team_#', 'cache', 'neon', 'failed', NULL, NULL, NULL, NULL, NULL, 'pw', 'no \"room\"', 3), \
     ('svc_#bad', 'team_#', 'bad', 'neon', 'asleep', NULL, NULL, NULL, NULL, NULL, 'pw', NULL, 4)",
    "INSERT INTO marketplace_links (service, project, target) VALUES ('svc_#db', 'prj_#a', 'production'), \
     ('svc_#db', 'prj_#a', 'preview'), ('svc_#db', 'prj_#b', 'production'), ('svc_#db', 'prj_#b', 'bad'), \
     ('svc_#cache', 'prj_#bad', 'production')",
    "INSERT INTO marketplace_backup_config (service, team, endpoint, region, bucket, access_key, sealed_secret, \
     schedule, connected_at) VALUES \
     ('svc_#db', 'team_#', 'https://s3.example.com', 'auto', 'backups', 'AKIA', 'secret', '0 4 * * *', 1), \
     ('svc_#cache', 'team_#', 'https://s3.example.com', 'auto', 'backups', '', 'nothing', NULL, 1)",
    "INSERT INTO storage_connections VALUES ('team_#', 'https://s3.example.com', 'eu', 'bucket-#', '', 'key', 'sealed', 1)",
    "INSERT INTO servers (id, team, agent_version, first_seen, last_seen) VALUES ('srv_#a', 'team_#', '0.1.0', 1, 7), \
     ('srv_#b', 'team_#', '0.1.0', 1, 9)",
];

const NOW: Timestamp = Timestamp::from_millis(10);

fn team(number: &str) -> TeamId {
    TeamId::parse(&format!("team_{number}")).unwrap()
}

/// Teams 1 and 2, with the same of everything.
async fn two_teams() -> PgStores {
    let (stores, ()) = fresh().await;
    for number in ["1", "2"] {
        for (id, name) in [("a", "shop"), ("b", "docs"), ("bad", "wiki")] {
            let made = project(&format!("prj_{number}{id}"), &format!("team_{number}"), name);
            ProjectStore::create(&stores, made).await.unwrap();
        }
        for rows in ROWS {
            // nosemgrep: sql-built-at-run-time -- this file's own statements, with a team's number written in
            let statement = sqlx::AssertSqlSafe(rows.replace('#', number));
            assert!(
                sqlx::query(statement).execute(&stores.pool).await.unwrap().rows_affected() > 0,
                "{rows}"
            );
        }
    }
    stores
}

/// What each table's own read says of `team`, put together as the list is.
async fn one_by_one(stores: &PgStores, team: &TeamId, now: Timestamp) -> MarketplaceList {
    let settled = |mut service: MarketplaceService| {
        service.settle(now);
        service.into()
    };
    MarketplaceList {
        services: stores.of_team(team).await.unwrap().into_iter().map(settled).collect(),
        projects: ProjectStore::list(stores, team).await.unwrap(),
        backed: stores.backups_to(team).await.unwrap(),
        bucket: StorageStore::connection(stores, team).await.unwrap().map(|its| its.place),
        called: ServerStore::list(stores, team)
            .await
            .unwrap()
            .into_iter()
            .map(|s| (s.id, s.last_seen))
            .collect(),
    }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone() {
    run(async {
        let stores = two_teams().await;
        for number in ["1", "2"] {
            let list = stores.marketplace_list(&team(number), NOW).await.unwrap();
            let shown: Vec<_> = list
                .services
                .iter()
                .map(|s| (s.name.as_str(), s.status.as_str(), s.links.len(), list.backed.contains_key(&s.id)))
                .collect();
            let expected = [
                ("busy", "backing_up", 0, false),
                ("cache", "failed", 1, true),
                ("over", "failed", 0, false),
                ("shop-db", "running", 3, true),
            ];
            assert_eq!(shown, expected, "work past its end is over, and `bad` is left out");
            assert_eq!((list.projects.len(), list.backed.len(), list.called.len()), (2, 2, 2), "{list:?}");
            assert_eq!(list, one_by_one(&stores, &team(number), NOW).await);
            let later = NOW.plus(WORK_LASTS);
            let list = stores.marketplace_list(&team(number), later).await.unwrap();
            assert_eq!(list, one_by_one(&stores, &team(number), later).await);
        }
    });
}

#[test]
fn a_team_with_nothing_is_read_as_nothing() {
    run(async {
        let stores = two_teams().await;
        assert_eq!(stores.marketplace_list(&team("3"), NOW).await.unwrap(), MarketplaceList::default());
    });
}

/// Neither a service's password nor what opens the bucket of its backups.
#[test]
fn no_password_or_key_leaves_the_database() {
    for hidden in ["sealed", "access_key", "secret", "*"] {
        assert!(!LIST.contains(hidden), "{hidden}");
    }
}

#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "service = ANY (ARRAY(SELECT id FROM marketplace_services WHERE team = $1))";
    let asked = LIST.replace(own, "team = $1");
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).filter(|read| !read.starts_with('(')).collect();
    assert_eq!(tables.len(), 6, "{tables:#?}");
    for table in tables {
        assert!(table.contains("team = $1"), "{table}");
    }
}

#[test]
fn every_table_is_read_by_an_index() {
    run(async {
        let (stores, ()) = fresh().await;
        let mut asked = stores.pool.pool().acquire().await.unwrap();
        // An empty table is read whole: that says nothing of what a full one does.
        sqlx::query("SET enable_seqscan = off").execute(&mut *asked).await.unwrap();
        // nosemgrep: sql-built-at-run-time -- this module's own statement, explained
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {LIST}"));
        let plan: Vec<String> =
            sqlx::query_scalar(explained).bind("team_1").fetch_all(&mut *asked).await.unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
    });
}
