//! Deleting a project on Postgres (decision 0193): it and every row kept for it go, in one transaction, and nothing
//! of another project does.

use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{ProjectId, ProjectSlug, TeamId, Timestamp};
use weft_ports::{AbuseStore, ProjectStore, TellsOfTakedowns, UploadStore};
use weft_testkit::tells_of_servers::word;

use super::{fresh, run};
use crate::PgStores;
use crate::project_deletion::{BY_ID, Deletion};

/// When the tests delete: any later than the rows they fill, made at 1.
const NOW: Timestamp = Timestamp::from_millis(1_800_000_000_000);

fn team() -> TeamId {
    TeamId::parse("team_default").unwrap()
}

fn named(name: &str) -> ProjectSlug {
    ProjectSlug::parse(name).unwrap()
}

/// One row for `project` (`prj_...`) in every table that keeps rows of a project, and an agent token for `name`.
async fn fill(stores: &PgStores, project: &str, name: &str) {
    let statements = [
        "INSERT INTO revisions (id, project, branch, status, created_at) VALUES ('rev_' || $1, $1, 'main', 'ready', 1)",
        "INSERT INTO aliases (project, current, previous, keep, version) VALUES ($1, 'rev_' || $1, '{}', 3, 1)",
        "INSERT INTO preview_removals (project, branch, newest, due_at) VALUES ($1, 'main', 'rev_' || $1, 1)",
        "INSERT INTO jobs (id, work_key, kind, project, revision, repo, branch, state, attempts, max_attempts, \
         renewals, max_renewals, created_at) VALUES ('job_' || $1, 'work_' || $1, 'build', $1, 'rev_' || $1, \
         'acme/shop', 'main', 'queued', 0, 1, 0, 1, 1)",
        "INSERT INTO env_vars (project, name, target, sealed, updated_at) VALUES ($1, 'API_URL', 'production', '\\x00', 1)",
        "INSERT INTO log_lines (project, revision, process, at, text) VALUES ($1, 'rev_' || $1, 'web', 1, 'hello')",
        "INSERT INTO build_log_lines (project, revision, at, text) VALUES ($1, 'rev_' || $1, 1, 'built')",
        "INSERT INTO domains (domain, project) VALUES ($2 || '.example.com', $1)",
        "INSERT INTO bypass_tokens (id, project, digest, scope, created_at) VALUES ('byp_' || $1, $1, 'd_' || $1, 'previews', 1)",
        "INSERT INTO placements (project, environment, server, memory_mb, placed_at) VALUES ($1, 'production', 'srv_1', 512, 1)",
        "INSERT INTO metric_minutes (project, revision, server, minute, requests, ok, redirects, client_errors, \
         server_errors, p50_us, p95_us, bytes_out) VALUES ($1, 'rev_' || $1, 'srv_1', 1, 1, 1, 0, 0, 0, 1, 1, 1)",
        "INSERT INTO uptime_checks (project, minute) VALUES ($1, 1)",
        "INSERT INTO uptime_standing (project, down, since, fails, last_minute) VALUES ($1, false, 1, 0, 1)",
        "INSERT INTO uptime_outages (project, started, reason) VALUES ($1, 1, 'down')",
        "INSERT INTO background_jobs (id, team, project, path, payload, created_at, state, attempts, max_attempts) \
         VALUES ('bgj_' || $1, 'team_default', $1, '/', '', 1, 'waiting', 0, 1)",
        "INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, \
         booked_at, changed_at) VALUES ('mov_' || $1, 'team_default', $1, 'production', 'srv_1', 'srv_2', 512, 'done', 'drain', 1, 1)",
        "INSERT INTO disk_writes (project, revision, server, writes, at) VALUES ($1, 'rev_' || $1, 'srv_1', '{}', 1)",
        "INSERT INTO uploads (id, team, project, bytes, sha256, place, created_at) VALUES ('upl_' || $1, 'team_default', $1, 1, 's', 'control-plane', 1)",
        "INSERT INTO app_state_words (server, team, at) VALUES ('srv_1', 'team_default', 1) ON CONFLICT DO NOTHING",
        "INSERT INTO app_states (server, project, revision, awake) VALUES ('srv_1', $1, 'rev_' || $1, 'running')",
        "INSERT INTO networks (team, name) VALUES ('team_default', 'pair') ON CONFLICT DO NOTHING",
        "INSERT INTO network_projects (team, network, project) VALUES ('team_default', 'pair', $1)",
        "INSERT INTO spreads (team, project, server, memory_mb, phase, made_at) VALUES ('team_default', $1, 'srv_2', 512, 'serving', 1)",
        "INSERT INTO share_links (id, project, branch, made_by, made_at, expires_at) VALUES ('shl_' || $1, $1, 'main', 'octocat', 1, 2)",
        "INSERT INTO app_key_rotations (project, generation, rotated_by, rotated_at) VALUES ($1, 1, 'octocat', 1)",
        "INSERT INTO app_key_given (project, revision, generation) VALUES ($1, 'rev_' || $1, 1)",
        "INSERT INTO named_accounts (project, login, github_id) VALUES ($1, 'octocat', 7)",
        "INSERT INTO abuse_reports (id, url, host, project, team, reason, details, reporter, times, first_at, last_at, \
         state) VALUES ('abr_' || $1, 'https://x', 'x', $1, 'team_default', 'spam', '', 'someone', 1, 1, 1, 'open')",
        "INSERT INTO takedowns (project, down, cleared, taken_by, reason, taken_at) VALUES ($1, false, true, 'op', 'spam', 1)",
        "INSERT INTO marketplace_services (id, team, name, template, status, sealed_password, created_at) \
         VALUES ('svc_' || $1, 'team_default', 'db-' || $1, 'neon', 'running', '\\x00', 1)",
        "INSERT INTO marketplace_links (service, project, target) VALUES ('svc_' || $1, $1, 'production')",
    ];
    for statement in statements {
        let query = sqlx::query(statement).bind(project);
        let query = if statement.contains("$2") { query.bind(name) } else { query };
        query.execute(&stores.pool).await.unwrap_or_else(|e| panic!("{statement}: {e}"));
    }
    sqlx::query(
        "INSERT INTO api_tokens (id, digest, login, created_at, agent_name, agent_project, agent_reach, team) \
         VALUES ('tok_' || $1, 'digest_' || $1, 'octocat', 1, 'claude', $1, 'production', 'team_default')",
    )
    .bind(name)
    .execute(&stores.pool)
    .await
    .unwrap();
}

pub(super) async fn project(stores: &PgStores, id: &str, name: &str) {
    sqlx::query("INSERT INTO projects (id, team, name, repo, created_at) VALUES ($1, 'team_default', $2, 'acme/x', 1)")
        .bind(id)
        .bind(name)
        .execute(&stores.pool)
        .await
        .unwrap();
}

/// The literal count of each table's rows for a project, by id or, for agent tokens, by name.
const COUNTS: &[(&str, &str)] = &[
    ("revisions", "SELECT count(*) FROM revisions WHERE project = $1"),
    ("aliases", "SELECT count(*) FROM aliases WHERE project = $1"),
    ("preview_removals", "SELECT count(*) FROM preview_removals WHERE project = $1"),
    ("jobs", "SELECT count(*) FROM jobs WHERE project = $1"),
    ("env_vars", "SELECT count(*) FROM env_vars WHERE project = $1"),
    ("log_lines", "SELECT count(*) FROM log_lines WHERE project = $1"),
    ("build_log_lines", "SELECT count(*) FROM build_log_lines WHERE project = $1"),
    ("domains", "SELECT count(*) FROM domains WHERE project = $1"),
    ("bypass_tokens", "SELECT count(*) FROM bypass_tokens WHERE project = $1"),
    ("placements", "SELECT count(*) FROM placements WHERE project = $1"),
    ("metric_minutes", "SELECT count(*) FROM metric_minutes WHERE project = $1"),
    ("uptime_checks", "SELECT count(*) FROM uptime_checks WHERE project = $1"),
    ("uptime_standing", "SELECT count(*) FROM uptime_standing WHERE project = $1"),
    ("uptime_outages", "SELECT count(*) FROM uptime_outages WHERE project = $1"),
    ("background_jobs", "SELECT count(*) FROM background_jobs WHERE project = $1"),
    ("moves", "SELECT count(*) FROM moves WHERE project = $1"),
    ("disk_writes", "SELECT count(*) FROM disk_writes WHERE project = $1"),
    ("uploads", "SELECT count(*) FROM uploads WHERE project = $1"),
    ("app_states", "SELECT count(*) FROM app_states WHERE project = $1"),
    ("network_projects", "SELECT count(*) FROM network_projects WHERE project = $1"),
    ("spreads", "SELECT count(*) FROM spreads WHERE project = $1"),
    ("share_links", "SELECT count(*) FROM share_links WHERE project = $1"),
    ("app_key_rotations", "SELECT count(*) FROM app_key_rotations WHERE project = $1"),
    ("app_key_given", "SELECT count(*) FROM app_key_given WHERE project = $1"),
    ("named_accounts", "SELECT count(*) FROM named_accounts WHERE project = $1"),
    ("takedowns", "SELECT count(*) FROM takedowns WHERE project = $1"),
    ("marketplace_links", "SELECT count(*) FROM marketplace_links WHERE project = $1"),
    ("api_tokens", "SELECT count(*) FROM api_tokens WHERE agent_project = $1"),
];

/// How many rows `table` keeps for `project`, by id or, for agent tokens, by name.
async fn kept(stores: &PgStores, table: &str, project: &str, name: &str) -> i64 {
    let counts =
        COUNTS.iter().find(|(named, _)| *named == table).unwrap_or_else(|| panic!("no count for {table}"));
    let value = if table == "api_tokens" { name } else { project };
    let (count,): (i64,) = sqlx::query_as(counts.1).bind(value).fetch_one(&stores.pool).await.unwrap();
    count
}

const TABLES: &[&str] = &[
    "revisions",
    "aliases",
    "preview_removals",
    "jobs",
    "env_vars",
    "log_lines",
    "build_log_lines",
    "domains",
    "bypass_tokens",
    "placements",
    "metric_minutes",
    "uptime_checks",
    "uptime_standing",
    "uptime_outages",
    "background_jobs",
    "moves",
    "disk_writes",
    "uploads",
    "app_states",
    "network_projects",
    "spreads",
    "share_links",
    "app_key_rotations",
    "app_key_given",
    "named_accounts",
    "takedowns",
    "marketplace_links",
    "api_tokens",
];

#[test]
fn deleting_a_project_takes_every_row_kept_for_it_and_nothing_of_another() {
    run(async {
        let (stores, ()) = fresh().await;
        project(&stores, "prj_shop", "shop").await;
        project(&stores, "prj_blog", "blog").await;
        fill(&stores, "prj_shop", "shop").await;
        fill(&stores, "prj_blog", "blog").await;
        let gone = stores.delete_project(&team(), &named("shop"), NOW).await.unwrap();
        assert_eq!(gone, Deletion::Gone { domains: vec!["shop.example.com".to_owned()] });
        for table in TABLES {
            assert_eq!(kept(&stores, table, "prj_shop", "shop").await, 0, "{table} still keeps rows of shop");
            assert_eq!(kept(&stores, table, "prj_blog", "blog").await, 1, "{table} lost rows of blog");
        }
        assert!(stores.by_id(&ProjectId::parse("prj_shop").unwrap()).await.unwrap().is_none());
        assert!(stores.by_id(&ProjectId::parse("prj_blog").unwrap()).await.unwrap().is_some());
        // Deleting it again, or another team's, finds nothing.
        assert_eq!(stores.delete_project(&team(), &named("shop"), NOW).await.unwrap(), Deletion::NoProject);
        let other = TeamId::parse("team_other").unwrap();
        assert_eq!(stores.delete_project(&other, &named("blog"), NOW).await.unwrap(), Deletion::NoProject);
    });
}

#[test]
fn forgets_the_memory_of_a_deleted_project() {
    run(async {
        let (stores, ()) = fresh().await;
        let delete = async |project: &weft_domain::Project| {
            let gone = stores.delete_project(&project.team, &project.name, NOW).await.unwrap();
            assert_eq!(gone, Deletion::Gone { domains: Vec::new() });
        };
        weft_testkit::project_memory::forgets_the_memory_of_a_deleted_project(&stores, delete).await;
    });
}

/// An archive in the team's bucket is found by its upload's record alone, so that outlives the project until the sweep has
/// removed both.
#[test]
fn keeps_the_record_of_a_folder_sent_to_the_teams_bucket_for_the_sweep() {
    run(async {
        let (stores, ()) = fresh().await;
        project(&stores, "prj_shop", "shop").await;
        sqlx::query(
            "INSERT INTO uploads (id, team, project, bytes, sha256, place, deployed, created_at) \
             VALUES ('upl_1', 'team_default', 'prj_shop', 1, 's', 'bucket', 'rev_1', 1)",
        )
        .execute(&stores.pool)
        .await
        .unwrap();
        let gone = stores.delete_project(&team(), &named("shop"), NOW).await.unwrap();
        assert!(matches!(gone, Deletion::Gone { .. }));
        stores.clear_left_behind(NOW).await.unwrap();
        let undeployed_for_an_hour = Timestamp::from_millis(2);
        let left = stores.due(undeployed_for_an_hour, Timestamp::from_millis(0), 10, 10).await.unwrap();
        assert_eq!(left.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(), ["upl_1"]);
        assert_eq!(left[0].deployed, None, "due an hour after it was made, not a day");
    });
}

/// A deploy, a variable or a domain asked for just before the deletion is written just after it: nothing refuses the
/// row, so the pass finds it. Each table is filled again, as if every request under way wrote one.
#[test]
fn what_is_written_for_a_project_as_it_goes_is_deleted_by_the_next_pass() {
    run(async {
        let (stores, ()) = fresh().await;
        project(&stores, "prj_shop", "shop").await;
        project(&stores, "prj_blog", "blog").await;
        fill(&stores, "prj_blog", "blog").await;
        stores.delete_project(&team(), &named("shop"), NOW).await.unwrap();
        fill(&stores, "prj_shop", "shop").await;
        stores.clear_left_behind(Timestamp::from_millis(NOW.as_millis() + 1000)).await.unwrap();
        for table in TABLES {
            assert_eq!(kept(&stores, table, "prj_shop", "shop").await, 0, "{table} still keeps rows of shop");
            assert_eq!(kept(&stores, table, "prj_blog", "blog").await, 1, "{table} lost rows of blog");
        }
        // A new project of the name has agent tokens of its own, which no later pass takes for the old one's.
        project(&stores, "prj_shop2", "shop").await;
        fill(&stores, "prj_shop2", "shop").await;
        stores.clear_left_behind(NOW).await.unwrap();
        assert_eq!(kept(&stores, "api_tokens", "prj_shop2", "shop").await, 1);
    });
}

/// Deleting a project is no way out of a takedown: made again under its name, it would be live in a minute, with
/// nothing against it.
#[test]
fn a_project_taken_down_is_deleted_only_once_it_is_put_back_and_its_reports_stay() {
    run(async {
        let (stores, ()) = fresh().await;
        project(&stores, "prj_shop", "shop").await;
        fill(&stores, "prj_shop", "shop").await;
        let shop = ProjectId::parse("prj_shop").unwrap();
        let reason = "Phishing".to_owned();
        let takedown = Takedown { project: shop.clone(), by: TakenDownBy::Check, reason, at: NOW };
        stores.take_down(&takedown).await.unwrap();
        assert_eq!(stores.delete_project(&team(), &named("shop"), NOW).await.unwrap(), Deletion::TakenDown);
        assert_eq!(stores.taken_down().await.unwrap(), [takedown]);
        stores.restore(&stores, &shop, &word(2, "put it back")).await.unwrap();
        sqlx::query("UPDATE abuse_reports SET state = 'open'").execute(&stores.pool).await.unwrap();
        assert!(matches!(
            stores.delete_project(&team(), &named("shop"), NOW).await.unwrap(),
            Deletion::Gone { .. }
        ));
        stores.clear_left_behind(NOW).await.unwrap();
        let reports = stores.open_reports().await.unwrap();
        assert_eq!(reports.len(), 1, "the operator's record of it stays");
        assert_eq!(reports[0].deleted_as, Some(named("shop")));
    });
}

/// Tables that name a project whose rows are not the team's to delete with it, and whose they are.
const NOT_THE_TEAMS: &[(&str, &str)] =
    &[("abuse_reports", "the operator's record of what the app was reported for (decision 0089)")];

/// Every table with a column naming a project is one deletion clears, or is somebody else's: a new such table fails
/// here until it is.
#[test]
fn every_table_that_names_a_project_is_cleared_when_it_is_deleted() {
    run(async {
        let (stores, ()) = fresh().await;
        let named: Vec<(String,)> = sqlx::query_as(
            "SELECT table_name::text FROM information_schema.columns WHERE table_schema = 'public' \
             AND column_name IN ('project', 'agent_project') ORDER BY table_name",
        )
        .fetch_all(&stores.pool)
        .await
        .unwrap();
        let cleared: Vec<&str> = BY_ID
            .iter()
            .map(|statement| statement.split_whitespace().nth(2).unwrap())
            .chain(["api_tokens"])
            .chain(NOT_THE_TEAMS.iter().map(|(table, _)| *table))
            .collect();
        for (table,) in named {
            assert!(
                cleared.contains(&table.as_str()),
                "{table} keeps rows of a project, and deleting it leaves them"
            );
        }
    });
}
