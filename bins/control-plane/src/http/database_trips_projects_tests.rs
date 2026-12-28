//! `projects.list` on a real Postgres, where one statement reads what the stores in memory are asked for one by one
//! (decision 0265): the same answer to each who may ask, for each of two teams with a row of every kind.

use std::sync::atomic::Ordering;
use std::time::Duration;

use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::{AbuseStore, JobQueue};

use super::super::project_list_teams_tests::{Deployed, plane};
use super::super::tests;
use super::relay::{new_database, run};
use super::{count, teams, verdict};

#[tokio::test]
async fn postgres_lists_each_of_two_teams_as_the_stores_in_memory_do_to_each_who_may_ask() {
    let alike = tests::state();
    let mut state = teams::plane(&new_database("projects_two").await).await;
    state.domains = alike.domains.clone();
    state.freeze_previews_after = alike.freeze_previews_after;
    state.names_published.store(false, Ordering::Relaxed);
    let (kept, memory) = (plane(state), plane(alike));
    let (ours, expected) = (Deployed::of(&kept, "octocat").await, Deployed::of(&memory, "octocat").await);
    let alone = expected.told().await;
    assert_eq!(ours.told().await, alone, "alone");
    let (theirs, others) = (Deployed::of(&kept, "hubot").await, Deployed::of(&memory, "hubot").await);
    assert_eq!(ours.told().await, alone, "beside another team");
    assert_eq!(theirs.told().await, others.told().await);
}

/// The sign-in check, and one.
const TRIPS: usize = 2;

/// Beside the domains and the builds that wait for a server (`CALLS`): a takedown, moves of apps with nothing routed, and
/// deploys that wait behind another's build, which each took reads of their own.
#[tokio::test]
async fn fifty_projects_that_move_and_wait_are_listed_in_as_many_trips_as_one() {
    let mut wrong = String::new();
    for size in [1, 50] {
        let url = new_database(&format!("projects_moved_{size}")).await;
        let state = teams::plane(&url).await;
        let jar = teams::two_teams(&state, size).await;
        teams::moved(&state, size).await;
        let team = TeamId::parse("team_octocat").unwrap();
        let ours: Vec<_> =
            state.projects().list(&team).await.unwrap().into_iter().map(|project| project.id).collect();
        let down = Takedown {
            project: ours.first().unwrap().clone(),
            by: TakenDownBy::Operator,
            reason: "Phishing".to_owned(),
            at: Timestamp::from_millis(1),
        };
        state.reports.take_down(&down).await.unwrap();
        let (server, now) = (ServerId::parse("srv_octocat_0").unwrap(), Timestamp::from_millis(1_000_000));
        let lease = Duration::from_secs(600);
        assert!(state.jobs.claim(&server, &ours, now, lease, &|_| true).await.unwrap().is_some());
        let (_, made) = count(&url, &jar, "projects.list").await;
        wrong.extend(verdict(&format!("projects.list of a team of {size}, all moved"), TRIPS, &made));
        run(
            &url,
            "UPDATE projects SET stops = 1, stopped_at = 1, stopped_by = 'octocat', \
             stop_waits = ARRAY(SELECT id FROM servers WHERE team = projects.team)",
        )
        .await;
        for call in ["projects.list", "projects.get"] {
            let (_, made) = count(&url, &jar, call).await;
            wrong.extend(verdict(&format!("{call} of a team of {size}, all stopped"), TRIPS, &made));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}
