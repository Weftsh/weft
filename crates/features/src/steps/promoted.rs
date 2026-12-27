//! `promoted-elsewhere.feature`: production pointed at a deployment its server has no build of (decision 0036), on two
//! real servers (`pool.rs`), one labelled for production and one for previews, with requests arriving throughout.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cucumber::{given, then, when};
use weft_domain::{EnvTarget, RevisionId, RevisionStatus, TeamId};
use weft_ports::{DeploymentStore, ServerStore};

use super::moves::ANSWER;
use super::pool::{WITHIN, pool, server};
use super::projects::weft;
use super::spreads_roll::asked;
use super::traffic::by_status;
use crate::world::{TOKEN, Weft};

/// The branch is deployed, built by the server its previews are placed on, and ready.
#[given(regex = r"^shop's preview of (\S+) runs on (srv_\d+)$")]
async fn a_preview_runs_on(world: &mut Weft, branch: String, id: String) {
    let outcome = weft(world, &format!("weft deploy shop --branch {branch}"), TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let deadline = Instant::now() + WITHIN;
    loop {
        let listed = state.deployments().list(&project).await.unwrap();
        let preview =
            listed.revisions.into_iter().find(|r| r.branch == branch).expect("it was just deployed");
        if preview.status == RevisionStatus::Ready {
            break;
        }
        assert!(Instant::now() < deadline, "the preview of {branch} is {:?}", preview.status);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let placed = state.servers.placements().await.unwrap();
    let on = placed.iter().find(|p| p.project == project && p.environment == EnvTarget::Preview);
    assert_eq!(on.map(|p| p.server.as_str()), Some(id.as_str()), "shop's previews are placed there");
}

/// Points shop's production at the deployment `id` itself, whatever it was made as, as promoting a preview did before
/// decision 0248: an app promoted then is served so until it is promoted or deployed again.
pub(super) async fn points_at(world: &mut Weft, id: &RevisionId) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let mut alias = state.deployments.alias(&project).await.unwrap();
    let read = alias.version();
    alias.promote(id, RevisionStatus::Ready, read).unwrap();
    state.deployments.save_alias(&project, &alias, read).await.unwrap();
    state.changes.announce(Some(&TeamId::first())).await;
}

#[given(regex = r"^production is pointed at deployment (\d+) itself, as before decision 0248$")]
#[when(regex = r"^production is pointed at deployment (\d+) itself, as before decision 0248$")]
async fn is_pointed_at(world: &mut Weft, n: usize) {
    let id = super::deployments::nth(world, n).await;
    points_at(world, &id).await;
}

/// Every request that arrived since they began to: answered by the deployment served before, then, from the first one
/// the new deployment answered on, by that alone.
#[then(regex = r#"^every request for shop was answered, "([^"]+)" and then "([^"]+)"$"#)]
async fn every_request_was_answered(world: &mut Weft, before: String, after: String) {
    assert_eq!(before, ANSWER, "what shop answered as the scenario began");
    let after = (200, after);
    let pool = pool(world);
    let deadline = Instant::now() + WITHIN;
    // The requests go on past the change, for the last of them to be the new deployment's.
    while pool.answered.lock().unwrap().iter().filter(|answer| **answer == after).count() < 20 {
        assert!(
            Instant::now() < deadline,
            "fewer than 20 were answered {after:?}: {}",
            by_status(&pool.answered)
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    if let Some((stop, _)) = &pool.traffic {
        stop.store(true, Ordering::SeqCst);
    }
    let answered = pool.answered.lock().unwrap().clone();
    let first = answered.iter().position(|answer| *answer == after).unwrap_or(answered.len());
    let wrong = |kept: &[(u16, String)], wanted: &(u16, String)| {
        kept.iter().filter(|answer| *answer != wanted).cloned().collect::<Vec<_>>()
    };
    let (old, new) = answered.split_at(first);
    let turned_away = [wrong(old, &(200, before)), wrong(new, &after)].concat();
    assert!(
        turned_away.is_empty(),
        "{} of {} requests were answered otherwise, the first {:?}",
        turned_away.len(),
        answered.len(),
        turned_away.first()
    );
}

/// The `n`th deployment of shop, counting from the first made, is the one `id` is said to go on serving.
#[then(regex = r"^`weft deployments list shop` says (srv_\d+) goes on serving deployment (\d+)$")]
async fn goes_on_serving(world: &mut Weft, id: String, n: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let listed = state.deployments().list(&project).await.unwrap();
    let nth = listed.revisions.iter().rev().nth(n.saturating_sub(1)).expect("shop has that deployment");
    let outcome = weft(world, "weft deployments list shop", TOKEN).await;
    let said = format!("goes on serving {}", nth.id);
    assert!(
        outcome.stdout.lines().any(|line| line.contains(&id) && line.contains(&said)),
        "{}",
        outcome.stdout
    );
}

#[then(regex = r"^(srv_\d+) (?:answers|comes to answer) shop's visitors with status (\d+)$")]
async fn answers_with_status(world: &mut Weft, id: String, status: u16) {
    let deadline = Instant::now() + WITHIN;
    loop {
        let answer = asked(world, &id).await;
        if answer.0 == status {
            return;
        }
        assert!(Instant::now() < deadline, "{id}'s router answered {answer:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[then(regex = r"^(srv_\d+) built each of shop's deployments once$")]
async fn built_each_once(world: &mut Weft, id: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let deployments = state.deployments().list(&project).await.unwrap().revisions.len();
    let built = server(world, &id).fetched.all();
    assert_eq!(built.len(), deployments, "{id} fetched the repository for each build: {built:?}");
}
