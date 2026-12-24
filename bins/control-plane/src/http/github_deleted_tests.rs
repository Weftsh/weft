//! A branch deleted on GitHub, attacked and used (decision 0258): what a delivery writes down and calls off, and what the
//! loop makes of it 7 days on. Held to `Deletion`, `Push`, `QuietPush` and `PassRemoves` of
//! `specs/tla/PreviewRemoval.tla`.

use std::sync::Arc;
use std::time::Duration;

use axum::http::Method;
use weft_domain::{Project, TeamId};
use weft_ports::{ActivityStore, Clock, DeletedBranches};

use super::*;
use crate::deleted_branches::look;
use crate::http::tests::call;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const BRANCH: &str = "feature/login";

/// The state on a clock the test moves, with the preview of [`BRANCH`] deployed by a push.
async fn deployed(mut state: AppState<InMemory>) -> (AppState<InMemory>, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::at(1));
    state.clock = Arc::clone(&clock) as Arc<dyn weft_ports::Clock>;
    says(&state, &push(&format!("refs/heads/{BRANCH}"), COMMIT)).await;
    assert_eq!(deployments(&state).await, 1);
    (state, clock)
}

/// GitHub delivers the push event `body`, which is accepted.
async fn says(state: &AppState<InMemory>, body: &str) -> Value {
    let (status, answer) = deliver(state, "push", body, Some(&signature(SECRET, body))).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    answer
}

fn deletion(reference: &str) -> String {
    let deleted = push(reference, "0000000000000000000000000000000000000000");
    deleted.replace("\"deleted\":false", "\"deleted\":true")
}

fn deletion_from(installation: u64) -> String {
    let mut deleted: Value = serde_json::from_str(&deletion("refs/heads/feature/login")).unwrap();
    deleted["installation"] = json!({ "id": installation });
    deleted.to_string()
}

async fn shop(state: &AppState<InMemory>) -> Project {
    state.projects().get(&TeamId::first(), "shop").await.unwrap()
}

/// The branches of shop whose removal waits.
async fn waiting(state: &AppState<InMemory>) -> Vec<String> {
    state.deployments.waiting_removals(&shop(state).await.id).await.unwrap().into_keys().collect()
}

/// Who removed each deployment of shop, newest first.
async fn removed(state: &AppState<InMemory>) -> Vec<Option<String>> {
    let all = state.deployments().list(&shop(state).await.id).await.unwrap().revisions;
    all.into_iter().map(|revision| revision.removed.map(|removed| removed.by)).collect()
}

/// What the team's activity says of previews removed: by whom, what and why.
async fn told(state: &AppState<InMemory>) -> Vec<(String, String, String)> {
    let all = state.activity.recent(&TeamId::first(), 100).await.unwrap();
    let of_removals = all.into_iter().filter(|entry| entry.what.starts_with("removed the preview"));
    of_removals.map(|entry| (entry.by, entry.what, entry.why)).collect()
}

#[tokio::test]
async fn a_deleted_branchs_preview_goes_7_days_after_the_first_delivery_and_is_told_once() {
    let (state, clock) = deployed(state().await).await;
    says(&state, &deletion("refs/heads/feature/login")).await;
    clock.advance(DAY * 6);
    says(&state, &deletion("refs/heads/feature/login")).await;
    look(&state).await;
    assert_eq!(removed(&state).await, [None], "it is there on day 6");
    clock.advance(DAY);
    look(&state).await;
    look(&state).await;
    assert_eq!(removed(&state).await, [Some("github".to_owned())]);
    let what = "removed the preview of feature/login of shop";
    let why = "its branch was deleted on GitHub 7 days before";
    assert_eq!(told(&state).await, [("github".to_owned(), what.to_owned(), why.to_owned())]);
}

/// The attack: whoever can send a deletion takes a preview away.
#[tokio::test]
async fn a_forged_an_unsigned_or_a_tampered_deletion_writes_nothing_down() {
    let (state, _) = deployed(state().await).await;
    let (body, other) = (deletion("refs/heads/feature/login"), deletion("refs/heads/feature/other"));
    for forged in [Some(signature("another secret", &body)), None, Some(signature(SECRET, &other))] {
        let (status, _) = deliver(&state, "push", &body, forged.as_deref()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(waiting(&state).await.is_empty(), "{forged:?}");
    }
}

/// The attack: an installation of the App on a repository of the same name takes another team's previews, or reads from
/// the answer who has a project on it.
#[tokio::test]
async fn a_deletion_from_an_installation_reaches_its_own_teams_projects_alone_and_the_answer_names_none() {
    let same = json!({ "deployments": [], "ignored": "refs/heads/feature/login" });
    for (linked_to, waits) in
        [(None, vec![]), (Some("team_gh_monalisa"), vec![]), (Some(TeamId::first().as_str()), vec![BRANCH])]
    {
        let (state, _) = deployed(with_the_app(linked_to).await).await;
        assert_eq!(says(&state, &deletion_from(7)).await, same);
        assert_eq!(waiting(&state).await, waits, "installation 7 is linked to {linked_to:?}");
    }
    let (state, _) = deployed(state().await).await;
    assert_eq!(says(&state, &deletion("refs/heads/feature/login")).await, same);
    assert_eq!(waiting(&state).await, [BRANCH], "a repository's own webhook reaches every project on it");
}

#[tokio::test]
async fn a_tag_the_production_branch_or_a_branch_never_deployed_writes_nothing_down() {
    let (state, _) = deployed(state().await).await;
    says(&state, &push("refs/heads/main", COMMIT)).await;
    for reference in ["refs/tags/feature/login", "refs/heads/main", "refs/heads/feature/other"] {
        assert_eq!(says(&state, &deletion(reference)).await["ignored"], reference);
        assert!(waiting(&state).await.is_empty(), "{reference}");
    }
}

/// The branch is gone, and there again, whatever the project does with its pushes.
#[tokio::test]
async fn a_project_that_builds_no_push_has_removals_written_down_and_called_off_all_the_same() {
    for quiet in ["auto-deploy off", "previews off", "taken down"] {
        let (state, _) = deployed(state().await).await;
        let team = TeamId::first();
        match quiet {
            "auto-deploy off" => drop(state.projects().set_auto_deploy(&team, "shop", false).await.unwrap()),
            "previews off" => {
                drop(state.projects().set_branch_previews_enabled(&team, "shop", false).await.unwrap());
            }
            _ => drop(state.abuse_reports().take_down("shop", "a report").await.unwrap()),
        }
        says(&state, &deletion("refs/heads/feature/login")).await;
        assert_eq!(waiting(&state).await, [BRANCH], "{quiet}");
        let answer = says(&state, &push("refs/heads/feature/login", &COMMIT.replace('1', "2"))).await;
        assert_eq!(answer["deployments"], json!([]), "{quiet}");
        assert!(waiting(&state).await.is_empty(), "{quiet}");
    }
}

#[tokio::test]
async fn a_branch_brought_back_at_its_commit_keeps_its_preview_and_builds_nothing() {
    let (state, clock) = deployed(state().await).await;
    says(&state, &deletion("refs/heads/feature/login")).await;
    clock.advance(DAY * 3);
    assert_eq!(says(&state, &push("refs/heads/feature/login", COMMIT)).await["deployments"], json!([]));
    clock.advance(DAY * 30);
    look(&state).await;
    assert_eq!(removed(&state).await, [None]);
}

#[tokio::test]
async fn a_branch_that_became_the_production_branch_loses_nothing_and_waits_no_more() {
    let (state, clock) = deployed(state().await).await;
    says(&state, &deletion("refs/heads/feature/login")).await;
    state.projects().set_production_branch(&TeamId::first(), "shop", BRANCH).await.unwrap();
    clock.advance(DAY * 7);
    look(&state).await;
    assert_eq!((removed(&state).await, waiting(&state).await.len()), (vec![None], 0));
    assert_eq!(told(&state).await, []);
}

/// `goes_at` of each deployment of shop, newest first, as `deployments.list` gives them.
async fn goes(state: &AppState<InMemory>) -> Vec<Option<u64>> {
    let app = router(state.clone());
    let (path, token) = ("/v1/projects/shop/deployments", "t".repeat(32));
    let (_, list) = call(&app, Method::GET, path, None, Some(&token)).await;
    list.as_array().unwrap().iter().map(|deployment| deployment["goes_at"].as_u64()).collect()
}

/// Deploys `branch` of shop, as its members do, and builds it.
async fn by_hand(state: &AppState<InMemory>, branch: &str) -> weft_domain::RevisionId {
    let made = state.builds().deploy(&shop(state).await, branch, None).await.unwrap().0;
    ready(state, &made.id).await;
    made.id
}

async fn ready(state: &AppState<InMemory>, id: &weft_domain::RevisionId) {
    let (shop, built) = (shop(state).await.id, weft_domain::BuildEnd::Ready);
    state.deployments().finish(&shop, id, built, Vec::new(), None, None).await.unwrap();
}

/// The state with the preview of [`BRANCH`] built, and its branch deleted; and when it goes.
async fn going() -> (AppState<InMemory>, u64) {
    let (state, clock) = deployed(state().await).await;
    let made = state.deployments().list(&shop(&state).await.id).await.unwrap().revisions.remove(0);
    ready(&state, &made.id).await;
    assert_eq!(goes(&state).await, [None]);
    says(&state, &deletion("refs/heads/feature/login")).await;
    (state, clock.now().plus(DAY * 7).as_millis())
}

#[tokio::test]
async fn the_list_says_when_a_deleted_branchs_preview_goes_until_the_branch_is_pushed() {
    let (state, due) = going().await;
    assert_eq!(goes(&state).await, [Some(due)]);
    says(&state, &push("refs/heads/feature/login", COMMIT)).await;
    assert_eq!(goes(&state).await, [None]);
}

#[tokio::test]
async fn one_deployed_since_the_branch_was_deleted_goes_on_no_day() {
    let (state, _) = going().await;
    by_hand(&state, BRANCH).await;
    assert_eq!(goes(&state).await, [None, None]);
}

#[tokio::test]
async fn no_day_is_said_where_another_branch_has_the_newer_deployment_at_the_address() {
    let (state, _) = going().await;
    by_hand(&state, "feature-login").await;
    assert_eq!(goes(&state).await, [None, None]);
}

/// Also when it is the deleted branch's newest (decision 0258).
#[tokio::test]
async fn what_production_serves_goes_on_no_day() {
    let (state, _) = deployed(state().await).await;
    let live = by_hand(&state, "main").await;
    state.projects().set_production_branch(&TeamId::first(), "shop", "trunk").await.unwrap();
    says(&state, &deletion("refs/heads/main")).await;
    assert_eq!(waiting(&state).await, ["main"]);
    let list = state.deployments().list(&shop(&state).await.id).await.unwrap();
    assert_eq!((list.production, goes(&state).await), (Some(live), vec![None, None]));
}
