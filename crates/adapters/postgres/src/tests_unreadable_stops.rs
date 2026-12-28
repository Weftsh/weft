//! That a team stopped a project: a row nobody can read is still stopped, and how many stops there were outlives a start.

use weft_domain::{Project, RevisionId};
use weft_testkit::project_store::stopped_project;

use super::*;

/// The three as every read has them: by id, and listed.
async fn read(stores: &PgStores) -> Vec<Project> {
    let team = TeamId::parse("team_a").unwrap();
    let listed = ProjectStore::list(stores, &team).await.unwrap();
    for project in &listed {
        assert_eq!(stores.by_id(&project.id).await.unwrap().as_ref(), Some(project));
    }
    listed
}

#[test]
fn a_stop_nobody_can_read_is_still_one_and_can_be_ended() {
    run(async {
        let (stores, ()) = fresh().await;
        // Kept in other words by a later release: a moment as text, for the one that has it.
        widened(&stores, "ALTER TABLE projects ALTER COLUMN stopped_at TYPE text").await;
        for (id, name) in [("prj_a", "blog"), ("prj_b", "shop")] {
            ProjectStore::create(&stores, project(id, "team_a", name)).await.unwrap();
        }
        sql(&stores, "UPDATE projects SET stopped_at = 'noon', stops = 1 WHERE id = 'prj_b'").await;
        let stopped: Vec<bool> = read(&stores).await.iter().map(|p| p.stopped.is_some()).collect();
        assert_eq!(stopped, [false, true], "and one that nobody stopped runs");
        assert!(stores.start(&id("prj_b")).await.unwrap());
        assert!(read(&stores).await.iter().all(|p| p.stopped.is_none()));
    });
}

#[test]
fn what_a_stop_says_that_nobody_can_read_starts_nothing_and_ends_no_wait() {
    run(async {
        let (stores, ()) = fresh().await;
        ProjectStore::create(&stores, stopped_project()).await.unwrap();
        sql(
            &stores,
            "UPDATE projects SET stopped_by = NULL, stop_starts_with = 'not a deploy', stops = -1, \
             stop_waits = '{srv_a,not a server}'",
        )
        .await;
        let found = read(&stores).await;
        let stop = found[0].stopped.as_ref().unwrap();
        assert_eq!((stop.number, stop.by.as_str(), &stop.starts_with), (0, "cannot-be-read", &None));
        let waits: Vec<&str> = stop.waits.iter().map(ServerId::as_str).collect();
        assert_eq!(waits, ["cannot-be-read", "srv_a"], "a server nobody can read is still waited for");
    });
}

/// The next stop takes a number above every earlier one's, so a start must not set the count back.
#[test]
fn a_start_leaves_the_number_of_the_stop_it_ended() {
    run(async {
        let (stores, ()) = fresh().await;
        let (shop, deploy) = (stopped_project(), RevisionId::parse("rev_1").unwrap());
        let blog = Project { stopped: shop.stopped.clone(), ..project("prj_2", "team_a", "blog") };
        for stopped in [&shop, &blog] {
            ProjectStore::create(&stores, stopped.clone()).await.unwrap();
        }
        assert!(stores.start(&shop.id).await.unwrap());
        assert!(stores.starts_with(&blog.id, &deploy, 2, None).await.unwrap());
        assert!(stores.started_by(&blog.id, &deploy).await.unwrap());
        let stops: Vec<i64> =
            sqlx::query_scalar("SELECT stops FROM projects").fetch_all(&stores.pool).await.unwrap();
        assert_eq!(stops, [2, 2]);
    });
}
