use weft_adapter_fakes::FakePullRequests;
use weft_application::NewProject;

use super::*;
use crate::http::tests::state;

async fn shop_of(state: &AppState<crate::state::InMemory>, team: &str) -> Project {
    let named = NewProject {
        name: "shop".to_owned(),
        repo: "acme/shop".to_owned(),
        root_directory: None,
        production_branch: None,
        dockerfile_path: None,
        node_version: None,
    };
    state.projects().create(&TeamId::parse(team).unwrap(), &named).await.unwrap()
}

/// Anyone may sign up, and a stranger's team makes a project of the operator's repository: the operator's own token would
/// write their preview's link on its pull requests, and say which are open.
#[tokio::test]
async fn the_operators_token_does_nothing_for_a_team_that_only_names_the_repository() {
    let pulls = FakePullRequests::default();
    pulls.open(&RepoRef::parse("acme/shop").unwrap(), 7, "feature/login");
    let mut state = state().with_pull_requests(pulls);
    state.open_sign_up = true;
    let (ours, theirs) =
        (shop_of(&state, TeamId::first().as_str()).await, shop_of(&state, "team_gh_mallory").await);
    assert!(state.commenter(&theirs).await.is_none());
    assert_eq!(state.open_pull_request(std::slice::from_ref(&theirs), "feature/login").await, None);
    assert_eq!(state.open_pull_request(&[ours], "feature/login").await, Some(7));
    // Where nobody signs up on their own, the operator let every team in, and its token comments for each as before.
    state.open_sign_up = false;
    assert_eq!(state.open_pull_request(&[theirs], "feature/login").await, Some(7));
}
