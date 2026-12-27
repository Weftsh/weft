//! That a pass of the autoscaler reads what apps did, what each deployment runs as, and which apps have their only build
//! where they run, once for every team (decision 1240). The teams of `LOOPS` do not say: each has a bucket, and none of
//! their projects has its previews placed.

use super::super::relay::{Trip, new_database, run};
use super::super::teams::{self, NOW};
use super::passes::World;

/// The last whole minute a pass at `NOW` goes by.
const MINUTE: u64 = 900_000;

/// Gives the one placed project of each team its previews on the same server, with a preview that served there, and then
/// makes as many like it as there are `each`. They set next to nothing aside, so that a pass has as little to do for many
/// as for one.
async fn with_previews(database: &str, each: usize) {
    let like = |table: &str, with: &str, from: &str| {
        format!(
            "INSERT INTO {table} SELECT (jsonb_populate_record(t, jsonb_build_object({with}))).* \
             FROM {table} t, {from}"
        )
    };
    let more = format!("generate_series(2, {each}) n");
    let placed = "WHERE project IN (SELECT project FROM placements)";
    let another = "'project', project || '_' || n";
    for statement in [
        "UPDATE placements SET memory_mb = 1".to_owned(),
        like(
            "revisions",
            "'id', id || '_preview', 'seq', nextval('revisions_seq_seq'), 'branch', 'b', 'environment', 'preview'",
            "(SELECT current FROM aliases) a WHERE a.current = t.id",
        ),
        like("placements", "'environment', 'preview'", "(SELECT 1) one"),
        format!(
            "INSERT INTO metric_minutes (project, revision, server, minute, requests, ok, redirects, client_errors, \
             server_errors, p50_us, p95_us, bytes_out, cpu_ms) \
             SELECT DISTINCT r.project, r.id, p.server, {MINUTE}, 1, 1, 0, 0, 0, 1, 1, 1, 1 \
             FROM revisions r JOIN placements p ON p.project = r.project WHERE r.status = 'ready'"
        ),
        like(
            "projects",
            "'id', id || '_' || n, 'name', name || '-' || n",
            &format!("{more} WHERE id IN (SELECT project FROM placements)"),
        ),
        like("metric_minutes", &format!("{another}, 'revision', revision || '_' || n"), &more),
        like("aliases", &format!("{another}, 'current', current || '_' || n"), &format!("{more} {placed}")),
        like(
            "revisions",
            &format!("{another}, 'id', id || '_' || n, 'seq', nextval('revisions_seq_seq')"),
            &format!("{more} {placed} AND status = 'ready'"),
        ),
        // Last, as the others go by it.
        like("placements", another, &more),
    ] {
        run(database, &statement).await;
    }
}

/// What a pass makes for `teams` teams of `each` projects with both their production and their previews placed, each team
/// with a bucket or none with one: all of it, and of that the reads of what deployments run as and of which are routed.
async fn a_pass(teams: usize, each: usize, bucket: bool) -> [usize; 3] {
    assert_eq!(NOW - NOW % 60_000, MINUTE + 60_000);
    let url = new_database(&format!("builds_{teams}_{each}_{bucket}")).await;
    let world = World::on(&url, teams, 1).await;
    with_previews(&url, each).await;
    if !bucket {
        run(&url, "DELETE FROM storage_connections").await;
    }
    let trips = world.count("autoscaler").await.trips;
    let with = |part: &str| {
        trips.iter().filter(|trip| matches!(trip, Trip::Ran(words) if words.contains(part))).count()
    };
    [
        trips.len(),
        with(" FROM unnest($1::text[], $2::text[]) AS named "),
        with(" FROM branches) found) newest "),
    ]
}

/// Each project with both placed had its alias and all it ever deployed read, one project after another.
#[tokio::test]
async fn fifty_projects_with_previews_cost_a_pass_no_more_than_one() {
    let (one, fifty) = tokio::join!(a_pass(10, 1, false), a_pass(10, 50, false));
    assert_eq!(one[1..], [1, 1], "asked once for all ten");
    assert_eq!(fifty, one);
}

/// Each team without a bucket had its own deployments read, to see which apps have their only build where they run.
#[tokio::test]
async fn a_team_without_a_bucket_costs_a_pass_no_more_than_one_with() {
    let (two, ten) = tokio::join!(a_pass(2, 1, true), a_pass(10, 1, true));
    let (two_without, ten_without) = tokio::join!(a_pass(2, 1, false), a_pass(10, 1, false));
    assert_eq!((two[2], ten[2], two_without[2]), (0, 0, 1), "with a bucket no build is asked for");
    assert_eq!(
        ten_without[0] - two_without[0],
        ten[0] - two[0],
        "{two:?} {ten:?} {two_without:?} {ten_without:?}"
    );
}

/// As with every read for all teams: no team is looked at, and the pass says why once.
#[tokio::test]
async fn a_read_of_what_apps_did_or_of_their_builds_that_fails_skips_the_pass() {
    let url = new_database("builds_unread").await;
    let state = teams::plane(&url).await;
    teams::two_teams(&state, 1).await;
    with_previews(&url, 1).await;
    let fails = async |table: &str| {
        run(&url, &format!("ALTER TABLE {table} RENAME TO away")).await;
        let looks = crate::autoscaler::autoscale_every_team(&state).await;
        assert!(looks.len() == 1 && looks[0].1.is_err(), "{table}: {looks:?}");
        run(&url, &format!("ALTER TABLE away RENAME TO {table}")).await;
    };
    fails("metric_minutes").await;
    // With a bucket the aliases are read for what each deployment runs as, and without one for the builds before that.
    fails("aliases").await;
    run(&url, "DELETE FROM storage_connections").await;
    run(&url, "DELETE FROM metric_minutes").await;
    fails("aliases").await;
    let looks = crate::autoscaler::autoscale_every_team(&state).await;
    assert!(looks.len() == 2 && looks.iter().all(|(_, look)| look.is_ok()), "{looks:?}");
}
