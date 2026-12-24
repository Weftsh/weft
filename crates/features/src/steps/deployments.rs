//! `deployments.feature`. Servers report builds through the control plane's own use case until agents exist.

use cucumber::{given, then, when};
use weft_domain::{ProjectId, Removed, RevisionId, Timestamp};
use weft_ports::DeploymentStore;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

async fn shop(world: &Weft) -> ProjectId {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap().id
}

/// Every deployment of `shop`, newest first, and the one production serves.
async fn deployments(world: &Weft) -> (Vec<RevisionId>, Option<RevisionId>) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let list = state.deployments().list(&shop(world).await).await.unwrap();
    (list.revisions.into_iter().map(|r| r.id).collect(), list.production)
}

async fn report_latest(world: &Weft, succeeded: bool) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let latest = deployments(world).await.0.into_iter().next().expect("nothing was deployed");
    let outcome = if succeeded {
        weft_domain::BuildEnd::Ready
    } else {
        weft_domain::BuildEnd::Failed("the build failed".to_owned())
    };
    state.deployments().finish(&shop(world).await, &latest, outcome, Vec::new(), None, None).await.unwrap();
}

#[when("a server reports the latest build succeeded")]
async fn latest_build_succeeded(world: &mut Weft) {
    report_latest(world, true).await;
}

#[given("a server reports the latest build failed")]
#[when("a server reports the latest build failed")]
async fn latest_build_failed(world: &mut Weft) {
    report_latest(world, false).await;
}

#[given("a deploy of main whose build succeeded")]
async fn a_successful_deploy_of_main(world: &mut Weft) {
    let outcome = weft(world, "weft deploy shop", TOKEN).await;
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    report_latest(world, true).await;
}

#[when("I promote the latest deployment")]
async fn i_promote_the_latest(world: &mut Weft) {
    let latest = deployments(world).await.0.into_iter().next().expect("nothing was deployed");
    world.last = Some(weft(world, &format!("weft promote shop {latest}"), TOKEN).await);
}

#[then("production serves the latest deployment")]
async fn production_serves_the_latest(world: &mut Weft) {
    let (all, production) = deployments(world).await;
    assert_eq!(production.as_ref(), all.first());
}

#[then("production serves nothing yet")]
async fn production_serves_nothing(world: &mut Weft) {
    assert_eq!(deployments(world).await.1, None);
}

#[then("production serves the first deployment")]
async fn production_serves_the_first(world: &mut Weft) {
    let (all, production) = deployments(world).await;
    assert_eq!(production.as_ref(), all.last());
}

#[then(expr = "the project has {int} deployments")]
async fn the_project_has(world: &mut Weft, count: usize) {
    assert_eq!(deployments(world).await.0.len(), count);
}

#[then(regex = r#"^`weft deployments list shop` marks it with "\*"$"#)]
async fn the_list_marks_production(world: &mut Weft) {
    let latest = deployments(world).await.0.into_iter().next().unwrap();
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    assert!(outcome.stdout.contains(&format!("* {latest}")), "{}", outcome.stdout);
}

/// The `n`th deployment of `shop`, counting from the first made.
pub(super) async fn nth(world: &Weft, n: usize) -> RevisionId {
    let all = deployments(world).await.0;
    all.into_iter().rev().nth(n.saturating_sub(1)).unwrap_or_else(|| panic!("shop has no deployment {n}"))
}

#[given(regex = r"^a server reports deployment (\d+)'s build succeeded$")]
#[when(regex = r"^a server reports deployment (\d+)'s build succeeded$")]
async fn nth_build_succeeded(world: &mut Weft, n: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let revision = nth(world, n).await;
    state
        .deployments()
        .finish(&shop(world).await, &revision, weft_domain::BuildEnd::Ready, Vec::new(), None, None)
        .await
        .unwrap();
}

#[then(regex = r"^production serves deployment (\d+)$")]
async fn production_serves_nth(world: &mut Weft, n: usize) {
    let wanted = nth(world, n).await;
    assert_eq!(deployments(world).await.1, Some(wanted));
}

#[given(regex = r"^I promote deployment (\d+)$")]
#[when(regex = r"^I promote deployment (\d+)$")]
async fn i_promote_nth(world: &mut Weft, n: usize) {
    let revision = nth(world, n).await;
    world.last = Some(weft(world, &format!("weft promote shop {revision}"), TOKEN).await);
}

/// The store's own step: `weft previews remove` refuses the production branch (decision 0258).
#[given(regex = r"^the deployments of (\S+) were removed$")]
async fn were_removed(world: &mut Weft, branch: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let removed = Removed { at: Timestamp::from_millis(1), by: "ana".to_owned() };
    let marked = state.deployments.remove_branch(&shop(world).await, &branch, None, removed).await.unwrap();
    assert!(!marked.is_empty(), "{branch} has no deployment");
}
