//! The two calls of a project's page, `projects.get` and `deployments.list`, on a real Postgres: as many trips however much
//! the project has, and the same answers as from the stores in memory (decision 0265).

use std::sync::atomic::Ordering;

use super::super::project_list_teams_tests::plane;
use super::super::project_pages_teams_tests::Paged;
use super::super::tests;
use super::relay::new_database;
use super::{CALLS, count_of, teams, verdict};

#[tokio::test]
async fn a_projects_page_is_read_in_as_many_trips_for_a_hundred_deployments_on_three_servers_as_for_one() {
    // Its one deployment is live, and nothing waits.
    const PROJECT: &str = "app-1";
    let url = new_database("pages").await;
    let state = teams::plane(&url).await;
    let jar = teams::two_teams(&state, 2).await;
    let mut wrong = String::new();
    for what in ["one deployment", "a hundred, ten of them waiting", "a hundred, on three servers"] {
        match what {
            "a hundred, ten of them waiting" => {
                assert_eq!(teams::deployed(&state, PROJECT, 100).await.len(), 10);
            }
            "a hundred, on three servers" => teams::spread(&state, PROJECT).await,
            _ => {}
        }
        for page in ["projects.get", "deployments.list"] {
            let (_, number, _) = CALLS.into_iter().find(|(call, ..)| *call == page).unwrap();
            let (_, made) = count_of(&url, &jar, page, PROJECT).await;
            wrong.extend(verdict(&format!("{page} of a project with {what}"), number, &made));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[tokio::test]
async fn postgres_shows_each_page_as_the_stores_in_memory_do_to_two_teams_with_projects_of_the_same_names() {
    let alike = tests::state();
    let mut state = teams::plane(&new_database("pages_two").await).await;
    state.domains = alike.domains.clone();
    state.freeze_previews_after = alike.freeze_previews_after;
    state.names_published.store(false, Ordering::Relaxed);
    let (kept, memory) = (plane(state), plane(alike));
    let (ours, expected) = (Paged::of(&kept, "octocat").await, Paged::of(&memory, "octocat").await);
    let alone = expected.told().await;
    assert_eq!(ours.told().await, alone, "alone");
    let (theirs, others) = (Paged::of(&kept, "hubot").await, Paged::of(&memory, "hubot").await);
    assert_eq!(ours.told().await, alone, "beside another team");
    assert_eq!(theirs.told().await, others.told().await);
}
