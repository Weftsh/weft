//! Who may open a team's apps, read in one go, against each table read by itself, with rows beside the rest that this
//! release cannot read.

use weft_domain::{ProjectId, TeamId, Timestamp};
use weft_ports::{AccountStore, BypassStore, NetworkStore, ShareLinkStore};
use weft_testkit::{heard_on_every_thread, traced_through};

use super::{OPENERS, RoutingOpeners};
use crate::PgStores;
use crate::server_list::tests::fill;
use crate::tests::{fresh, run};

/// A link that ran out at this time is named no longer.
const ENDS_AFTER: Timestamp = Timestamp::from_millis(5);

/// For each table, rows that read back and one, with `bad` in it, that does not. `#` is the team's number.
const ROWS: [&str; 6] = [
    "INSERT INTO projects SELECT (jsonb_populate_record(p, '{\"id\": \"bad #\", \"name\": \"odd-#\"}')).* \
     FROM projects p WHERE id = 'prj_#b'",
    "INSERT INTO share_links (id, project, branch, made_by, made_at, expires_at, revoked_by, revoked_at) VALUES \
     ('shl_#named', 'prj_#a', 'main', 'octocat', 1, 6, 'octocat', 2), \
     ('shl_#first', 'prj_#b', 'main', 'octocat', 1, 9, 'octocat', 2), \
     ('shl_#over', 'prj_#a', 'main', 'octocat', 1, 5, 'octocat', 2), \
     ('shl_#good', 'prj_#a', 'main', 'octocat', 1, 9, NULL, NULL), \
     ('shl_#bad', 'bad #', 'main', 'octocat', 1, 9, 'octocat', 2)",
    "INSERT INTO bypass_tokens (id, project, digest, scope, created_at) VALUES \
     ('byp_#z', 'prj_#a', 'digest-#z', 'previews', 1), \
     ('byp_#a', 'prj_#a', 'digest-#a', 'previews-and-production', 2), \
     ('byp_#bad', 'bad #', 'digest-#bad', 'previews', 1)",
    "INSERT INTO members (team, login, github_id, added_at) VALUES \
     ('team_#', 'octocat-#', 583231, 1), ('team_#', 'Zoe-#', NULL, 2), ('team_#', 'bad-#', -1, 1)",
    "INSERT INTO networks (team, name, previews_reach_production) VALUES \
     ('team_#', 'inner-#', true), ('team_#', 'empty-#', false), ('team_#', 'bad #', false)",
    "INSERT INTO network_projects (team, network, project) VALUES \
     ('team_#', 'inner-#', 'prj_#b'), ('team_#', 'inner-#', 'prj_#a'), ('team_#', 'inner-#', 'bad #')",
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
async fn one_by_one(stores: &PgStores, team: &TeamId) -> RoutingOpeners {
    let prefix = team.as_str().replace("team_", "prj_");
    let ids = ["a", "b", "bad"].map(|id| ProjectId::parse(&format!("{prefix}{id}")).unwrap());
    RoutingOpeners {
        revoked: ShareLinkStore::revoked(stores, &ids, ENDS_AFTER).await.unwrap(),
        bypass: BypassStore::of_projects(stores, &ids).await.unwrap(),
        members: AccountStore::members(stores, team).await.unwrap(),
        networks: NetworkStore::of_team(stores, team).await.unwrap(),
    }
}

#[test]
fn reads_what_each_table_s_own_read_does_for_one_team_alone_and_says_the_rows_it_leaves_out() {
    heard_on_every_thread();
    run(async {
        let (stores, team) = two_teams().await;
        let (openers, said) = traced_through(stores.routing_openers(&team, ENDS_AFTER)).await;
        let openers = openers.unwrap();
        let shown = format!("{openers:?}");
        assert!(!shown.contains("bad"), "{shown}");
        // Every id, digest and name of the other team has its number.
        for theirs in ["team_2", "prj_2", "shl_2", "byp_2", "digest-2", "octocat-2", "zoe-2", "inner-2"] {
            assert!(!shown.contains(theirs), "{theirs}: {shown}");
        }
        let RoutingOpeners { revoked, bypass, members, networks } = &openers;
        let links: Vec<_> = revoked.iter().map(|(of, id)| (of.as_str(), id.as_str())).collect();
        assert_eq!(links, [("prj_1a", "shl_1named"), ("prj_1b", "shl_1first")]);
        let digests: Vec<_> = bypass.iter().map(|(_, token)| token.digest.as_str()).collect();
        assert_eq!(digests, ["digest-1z", "digest-1a"], "in the order they were made");
        let ids: Vec<_> = members.iter().map(|m| (m.login.as_str(), m.github_id)).collect();
        assert_eq!(ids, [("zoe-1", None), ("octocat-1", Some(583_231))]);
        let sizes: Vec<_> = networks.iter().map(|n| (n.name.as_str(), n.projects.len())).collect();
        assert_eq!(sizes, [("empty-1", 0), ("inner-1", 2)]);
        let mut tables: Vec<&str> =
            said.iter().filter_map(|s| s.fields.get("error")?.split('`').nth(1)).collect();
        tables.sort_unstable();
        tables.dedup();
        let read = ["bypass_tokens", "members", "network_projects", "networks", "share_links"];
        assert_eq!(tables, read, "{said:?}");
        assert_eq!(openers, one_by_one(&stores, &team).await);
    });
}

#[test]
fn a_team_with_nothing_is_read_as_nothing() {
    run(async {
        let (stores, _) = two_teams().await;
        let nobody = TeamId::parse("team_3").unwrap();
        let openers = stores.routing_openers(&nobody, ENDS_AFTER).await.unwrap();
        let nothing = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        assert_eq!((openers.revoked, openers.bypass, openers.members, openers.networks), nothing);
    });
}

/// Every table is read by the team, or by the ids of what was read by it.
#[test]
fn every_table_is_asked_for_the_team_s_rows_alone() {
    let own = "project = ANY (ARRAY(SELECT id FROM projects WHERE team = $1))";
    let asked = OPENERS.replace(own, "team = $1");
    let tables: Vec<&str> = asked.split(" FROM ").skip(1).collect();
    assert_eq!(tables.len(), 5, "{tables:#?}");
    for table in tables {
        assert!(table.contains(" WHERE team = $1"), "{table}");
    }
    assert!(!OPENERS.contains(';') && OPENERS.starts_with("SELECT "), "one statement: {OPENERS}");
}

/// A router tells a token by its digest: nothing the token could be made from again leaves the database.
#[test]
fn of_a_token_only_its_digest_is_asked_for() {
    let read = "json_build_array(project, id, digest, scope, created_at) ORDER BY project, created_at, id)::text \
                FROM bypass_tokens WHERE ";
    assert!(OPENERS.contains(read), "{OPENERS}");
    assert_eq!(OPENERS.matches("token").count(), 1, "the name of the table alone: {OPENERS}");
    for secret in ["*", "sealed", "secret", "key"] {
        assert!(!OPENERS.contains(secret), "{secret}: {OPENERS}");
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
        let explained = sqlx::AssertSqlSafe(format!("EXPLAIN {OPENERS}"));
        let plan: Vec<String> =
            sqlx::query_scalar(explained).bind("team_1").bind(5_i64).fetch_all(&mut *asked).await.unwrap();
        assert!(!plan.iter().any(|line| line.contains("Seq Scan")), "{plan:#?}");
        let read = ["share_links_by_project", "bypass_tokens_by_project", "members_pkey", "networks_pkey"];
        for index in read.into_iter().chain(["network_projects_pkey"]) {
            assert!(plan.iter().any(|line| line.contains(index)), "{index}: {plan:#?}");
        }
    });
}
