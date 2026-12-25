//! Forward-only migrations, embedded in the binary and applied in order at start. Several control-plane
//! instances starting at once take turns on an advisory lock, so each migration runs exactly once.

use std::time::Duration;

use sqlx::{Connection, PgConnection};

use crate::connections::answered;

/// Its number, its name and its SQL.
type Migration = (i32, &'static str, &'static str);

/// Every migration, in order. A new one is appended here; an applied one is never edited.
const MIGRATIONS: &[Migration] = &[
    (1, "initial", include_str!("../migrations/0001_initial.sql")),
    (2, "env", include_str!("../migrations/0002_env.sql")),
    (3, "revision_warnings", include_str!("../migrations/0003_revision_warnings.sql")),
    (4, "logs", include_str!("../migrations/0004_logs.sql")),
    (5, "domains", include_str!("../migrations/0005_domains.sql")),
    (6, "bypass_tokens", include_str!("../migrations/0006_bypass_tokens.sql")),
    (7, "root_directory", include_str!("../migrations/0007_root_directory.sql")),
    (8, "accounts", include_str!("../migrations/0008_accounts.sql")),
    (9, "server_connections", include_str!("../migrations/0009_server_connections.sql")),
    (10, "host_keys", include_str!("../migrations/0010_host_keys.sql")),
    (11, "project_access", include_str!("../migrations/0011_project_access.sql")),
    (12, "clouds", include_str!("../migrations/0012_clouds.sql")),
    (13, "placements", include_str!("../migrations/0013_placements.sql")),
    (14, "activity_and_scaling", include_str!("../migrations/0014_activity_and_scaling.sql")),
    (15, "server_standing", include_str!("../migrations/0015_server_standing.sql")),
    (16, "server_labels", include_str!("../migrations/0016_server_labels.sql")),
    (17, "agent_tokens", include_str!("../migrations/0017_agent_tokens.sql")),
    (18, "idempotency_keys", include_str!("../migrations/0018_idempotency_keys.sql")),
    (19, "rebuilds", include_str!("../migrations/0019_rebuilds.sql")),
    (20, "rebuild_rounds", include_str!("../migrations/0020_rebuild_rounds.sql")),
    (21, "rollback_holds", include_str!("../migrations/0021_rollback_holds.sql")),
    (22, "teams", include_str!("../migrations/0022_teams.sql")),
    (23, "servers_by_team", include_str!("../migrations/0023_servers_by_team.sql")),
    (24, "clouds_by_team", include_str!("../migrations/0024_clouds_by_team.sql")),
    (25, "github_installations", include_str!("../migrations/0025_github_installations.sql")),
    (26, "storage_connections", include_str!("../migrations/0026_storage_connections.sql")),
    (27, "server_addresses", include_str!("../migrations/0027_server_addresses.sql")),
    (28, "project_freeze", include_str!("../migrations/0028_project_freeze.sql")),
    (29, "build_logs", include_str!("../migrations/0029_build_logs.sql")),
    (30, "metrics", include_str!("../migrations/0030_metrics.sql")),
    (31, "uptime", include_str!("../migrations/0031_uptime.sql")),
    (32, "project_firewall", include_str!("../migrations/0032_project_firewall.sql")),
    (33, "background_jobs", include_str!("../migrations/0033_background_jobs.sql")),
    (34, "production_branch", include_str!("../migrations/0034_production_branch.sql")),
    (35, "personal_tokens_run_out", include_str!("../migrations/0035_personal_tokens_run_out.sql")),
    (36, "skipped_deploys", include_str!("../migrations/0036_skipped_deploys.sql")),
    (37, "pushed_builds", include_str!("../migrations/0037_pushed_builds.sql")),
    (38, "agent_rollouts", include_str!("../migrations/0038_agent_rollouts.sql")),
    (39, "agents_update_themselves", include_str!("../migrations/0039_agents_update_themselves.sql")),
    (40, "ssh_keys_may_be_revoked", include_str!("../migrations/0040_ssh_keys_may_be_revoked.sql")),
    (41, "moves", include_str!("../migrations/0041_moves.sql")),
    (42, "moves_off_a_server", include_str!("../migrations/0042_moves_off_a_server.sql")),
    (43, "cloud_prices", include_str!("../migrations/0043_cloud_prices.sql")),
    (44, "servers_offline", include_str!("../migrations/0044_servers_offline.sql")),
    (45, "revision_running", include_str!("../migrations/0045_revision_running.sql")),
    (46, "disk_writes", include_str!("../migrations/0046_disk_writes.sql")),
    (47, "run_jobs", include_str!("../migrations/0047_run_jobs.sql")),
    (48, "revision_smoke", include_str!("../migrations/0048_revision_smoke.sql")),
    (49, "routers_and_edge_addresses", include_str!("../migrations/0049_routers_and_edge_addresses.sql")),
    (50, "edges", include_str!("../migrations/0050_edges.sql")),
    (51, "billing", include_str!("../migrations/0051_billing.sql")),
    (52, "allowances", include_str!("../migrations/0052_allowances.sql")),
    (53, "abuse", include_str!("../migrations/0053_abuse.sql")),
    (54, "server_cpus", include_str!("../migrations/0054_server_cpus.sql")),
    (55, "build_servers", include_str!("../migrations/0055_build_servers.sql")),
    (56, "uploads", include_str!("../migrations/0056_uploads.sql")),
    (57, "app_states", include_str!("../migrations/0057_app_states.sql")),
    (58, "project_build", include_str!("../migrations/0058_project_build.sql")),
    (59, "alerts", include_str!("../migrations/0059_alerts.sql")),
    (60, "challenges", include_str!("../migrations/0060_challenges.sql")),
    (61, "revision_github", include_str!("../migrations/0061_revision_github.sql")),
    (62, "routed_revisions", include_str!("../migrations/0062_routed_revisions.sql")),
    (63, "networks", include_str!("../migrations/0063_networks.sql")),
    (64, "server_router_keys", include_str!("../migrations/0064_server_router_keys.sql")),
    (65, "server_plain_processes", include_str!("../migrations/0065_server_plain_processes.sql")),
    (66, "project_imported_from", include_str!("../migrations/0066_project_imported_from.sql")),
    (67, "server_bucket_away", include_str!("../migrations/0067_server_bucket_away.sql")),
    (68, "drop_cloud_accounts", include_str!("../migrations/0068_drop_cloud_accounts.sql")),
    (69, "secret_key_holders", include_str!("../migrations/0069_secret_key_holders.sql")),
    (70, "spreads", include_str!("../migrations/0070_spreads.sql")),
    (71, "spread_servers", include_str!("../migrations/0071_spread_servers.sql")),
    (72, "install_keys", include_str!("../migrations/0072_install_keys.sql")),
    (73, "call_keys", include_str!("../migrations/0073_call_keys.sql")),
    (74, "share_links", include_str!("../migrations/0074_share_links.sql")),
    (75, "app_keys", include_str!("../migrations/0075_app_keys.sql")),
    (76, "cloud_sizes", include_str!("../migrations/0076_cloud_sizes.sql")),
    (77, "billing_discounts", include_str!("../migrations/0077_billing_discounts.sql")),
    (78, "project_names_per_team", include_str!("../migrations/0078_project_names_per_team.sql")),
    (79, "alert_fatigue", include_str!("../migrations/0079_alert_fatigue.sql")),
    (80, "branch_previews", include_str!("../migrations/0080_branch_previews.sql")),
    (81, "uptime_alert_noise", include_str!("../migrations/0081_uptime_alert_noise.sql")),
    (82, "referrals", include_str!("../migrations/0082_referrals.sql")),
    (83, "revision_commit_message", include_str!("../migrations/0083_revision_commit_message.sql")),
    (84, "env_write_only", include_str!("../migrations/0084_env_write_only.sql")),
    (85, "auto_deploy", include_str!("../migrations/0085_auto_deploy.sql")),
    (86, "worker_only", include_str!("../migrations/0086_worker_only.sql")),
    (87, "app_state_tls", include_str!("../migrations/0087_app_state_tls.sql")),
    (88, "server_hygiene", include_str!("../migrations/0088_server_hygiene.sql")),
    (89, "marketplace", include_str!("../migrations/0089_marketplace.sql")),
    (90, "webhooks", include_str!("../migrations/0090_webhooks.sql")),
    (91, "words_of_removed_servers", include_str!("../migrations/0091_words_of_removed_servers.sql")),
    (92, "token_clients", include_str!("../migrations/0092_token_clients.sql")),
    (93, "env_var_service", include_str!("../migrations/0093_env_var_service.sql")),
    (94, "marketplace_work", include_str!("../migrations/0094_marketplace_work.sql")),
    (95, "people_by_github_account", include_str!("../migrations/0095_people_by_github_account.sql")),
    (96, "teams_founded", include_str!("../migrations/0096_teams_founded.sql")),
    (97, "tokens_of_the_removed", include_str!("../migrations/0097_tokens_of_the_removed.sql")),
    (98, "invitations", include_str!("../migrations/0098_invitations.sql")),
    (99, "jobs_by_project", include_str!("../migrations/0099_jobs_by_project.sql")),
    (100, "projects_by_scope", include_str!("../migrations/0100_projects_by_scope.sql")),
    (101, "what_outlives_a_project", include_str!("../migrations/0101_what_outlives_a_project.sql")),
    (102, "server_router_version", include_str!("../migrations/0102_server_router_version.sql")),
    (103, "untold_builds", include_str!("../migrations/0103_untold_builds.sql")),
    (104, "edge_region", include_str!("../migrations/0104_edge_region.sql")),
    (105, "edge_names_left", include_str!("../migrations/0105_edge_names_left.sql")),
    (106, "alert_confirmations", include_str!("../migrations/0106_alert_confirmations.sql")),
    (107, "agent_rollout_teams", include_str!("../migrations/0107_agent_rollout_teams.sql")),
    (108, "server_address_held", include_str!("../migrations/0108_server_address_held.sql")),
    (109, "referral_award", include_str!("../migrations/0109_referral_award.sql")),
    (110, "edge_asked", include_str!("../migrations/0110_edge_asked.sql")),
    (111, "cloud_server_costs", include_str!("../migrations/0111_cloud_server_costs.sql")),
    (112, "passed_over", include_str!("../migrations/0112_passed_over.sql")),
    (113, "clients_that_read", include_str!("../migrations/0113_clients_that_read.sql")),
    (114, "stands_in_for", include_str!("../migrations/0114_stands_in_for.sql")),
    (115, "edge_routes", include_str!("../migrations/0115_edge_routes.sql")),
    (116, "processor_kinds", include_str!("../migrations/0116_processor_kinds.sql")),
    (117, "edge_address_said", include_str!("../migrations/0117_edge_address_said.sql")),
    (118, "promoted_from", include_str!("../migrations/0118_promoted_from.sql")),
    (119, "stripe_events", include_str!("../migrations/0119_stripe_events.sql")),
    (120, "last_move_of_an_app", include_str!("../migrations/0120_last_move_of_an_app.sql")),
    (121, "agent_rollout_hours", include_str!("../migrations/0121_agent_rollout_hours.sql")),
    (122, "ssh_installs", include_str!("../migrations/0122_ssh_installs.sql")),
    (123, "move_led_at", include_str!("../migrations/0123_move_led_at.sql")),
    (124, "removed_deployments", include_str!("../migrations/0124_removed_deployments.sql")),
    (125, "fullest_instance", include_str!("../migrations/0125_fullest_instance.sql")),
    (126, "published_names", include_str!("../migrations/0126_published_names.sql")),
    (127, "preview_removals", include_str!("../migrations/0127_preview_removals.sql")),
    (128, "memory_figures", include_str!("../migrations/0128_memory_figures.sql")),
    (129, "server_lines", include_str!("../migrations/0129_server_lines.sql")),
    (130, "analytics_key", include_str!("../migrations/0130_analytics_key.sql")),
    (131, "referral_award_moved", include_str!("../migrations/0131_referral_award_moved.sql")),
    (132, "who_has_the_say", include_str!("../migrations/0132_who_has_the_say.sql")),
    (133, "edge_read_at", include_str!("../migrations/0133_edge_read_at.sql")),
    (134, "referral_taken_at", include_str!("../migrations/0134_referral_taken_at.sql")),
    (135, "bucket_passes", include_str!("../migrations/0135_bucket_passes.sql")),
];

/// An arbitrary, fixed key for `pg_advisory_xact_lock`: "weft" in ASCII.
const LOCK: i64 = 0x7765_6674;

#[cfg(test)]
pub(crate) const COUNT: usize = MIGRATIONS.len();

/// Over `connection`, which has `within` to begin.
pub(crate) async fn migrate(connection: &mut PgConnection, within: Duration) -> Result<(), sqlx::Error> {
    apply(connection, within, MIGRATIONS).await
}

/// The schema of the release before the migration `name`, for a test of what that migration makes of rows from then.
#[cfg(test)]
pub(crate) async fn migrate_before(pool: &crate::Connections, name: &str) {
    let at = MIGRATIONS.iter().position(|(_, named, _)| *named == name).unwrap();
    migrate_first(pool, at).await;
}

/// The schema after the first `many` migrations.
#[cfg(test)]
pub(crate) async fn migrate_first(pool: &crate::Connections, many: usize) {
    let mut connection = pool.pool().acquire().await.unwrap();
    apply(&mut connection, Duration::from_secs(10), &MIGRATIONS[..many]).await.unwrap();
}

async fn apply(
    connection: &mut PgConnection,
    within: Duration,
    migrations: &[Migration],
) -> Result<(), sqlx::Error> {
    let mut tx = answered(within, connection.begin()).await?;
    // Another control plane's migrations may take longer than a request waits for a lock.
    sqlx::query("SET LOCAL lock_timeout = 0").execute(&mut *tx).await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(LOCK).execute(&mut *tx).await?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS weft_migrations (version integer PRIMARY KEY, name text NOT NULL, \
         applied_at timestamptz NOT NULL DEFAULT now())",
    )
    .execute(&mut *tx)
    .await?;
    let (applied,): (i32,) =
        sqlx::query_as("SELECT COALESCE(MAX(version), 0) FROM weft_migrations").fetch_one(&mut *tx).await?;
    for (version, name, sql) in migrations.iter().filter(|(v, _, _)| *v > applied) {
        // Our own migrations, compiled into the binary: nothing from outside reaches this string.
        // nosemgrep: sql-built-at-run-time
        sqlx::raw_sql(sqlx::AssertSqlSafe(*sql)).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO weft_migrations (version, name) VALUES ($1, $2)")
            .bind(version)
            .bind(name)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

#[cfg(test)]
#[path = "ends_tests.rs"]
mod ends_tests;

#[cfg(test)]
mod tests {
    use super::MIGRATIONS;

    #[test]
    fn numbers_migrations_one_by_one_from_one() {
        for (i, (version, name, sql)) in MIGRATIONS.iter().enumerate() {
            assert_eq!(usize::try_from(*version).unwrap(), i + 1);
            assert!(!name.is_empty() && !sql.trim().is_empty());
        }
    }

    #[test]
    fn lists_every_migration_file() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
        let mut files: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".sql"))
            .collect();
        files.sort();
        let listed: Vec<String> =
            MIGRATIONS.iter().map(|(version, name, _)| format!("{version:04}_{name}.sql")).collect();
        assert_eq!(listed, files, "a migration file that is not listed here never runs");
    }

    /// A migration removes something only as a contract step that says why (decision 0112), never by the way.
    #[test]
    fn removes_from_the_schema_only_in_a_contract_step() {
        for (_, name, sql) in MIGRATIONS {
            let says_why = sql.lines().any(|line| {
                line.trim_start().strip_prefix("-- contract:").is_some_and(|why| !why.trim().is_empty())
            });
            let upper = sql.to_ascii_uppercase();
            for removal in ["DROP TABLE", "DROP COLUMN", "RENAME"] {
                assert!(
                    says_why || !upper.contains(removal),
                    "migration {name} has {removal}: expand first, contract in a later migration that says why"
                );
            }
        }
    }
}
