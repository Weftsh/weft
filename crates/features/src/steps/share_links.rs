//! Steps for revoking one share link and listing a project's links (decision 0186).

use std::time::Duration;

use cucumber::{given, then, when};
use weft_domain::TeamId;

use super::access_policy::{share_link_of, share_links_made};
use super::logs::the_logs_show;
use super::preview_sign_in::open_as;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// The id of the first link `weft share` made in this scenario, as it printed it.
fn first_id(world: &Weft) -> String {
    let made = share_links_made(world);
    let first = made.first().expect("no `weft share` ran");
    let at = first.find("shl_").expect("`weft share` printed no link id");
    first[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect()
}

async fn revoke_first(world: &mut Weft, project: &str) {
    let command = format!("weft share-links revoke {project} {}", first_id(world));
    let outcome = weft(world, &command, TOKEN).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

/// Written to the store: each is one `weft share`, and the scenario is about the ones after them.
#[given(regex = r"^(\S+) has (\d+) share links that last (\d+) days$")]
async fn has_share_links(world: &mut Weft, project: String, count: usize, days: u64) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&TeamId::first(), &project).await.unwrap().id;
    let lasts = Duration::from_secs(days * 24 * 3600);
    for _ in 0..count {
        state.share_links().make(&project, "feature/login", "octocat", lasts).await.unwrap();
    }
}

#[given("I revoked the first share link")]
async fn revoked_the_first(world: &mut Weft) {
    revoke_first(world, "shop").await;
    let last = world.last();
    assert_eq!(last.code, 0, "{last:?}");
}

#[when("I revoke the first share link")]
#[when("I revoke the first share link again")]
async fn revoke_the_first(world: &mut Weft) {
    revoke_first(world, "shop").await;
}

#[when(regex = r"^I revoke the first share link as a link of (\S+)$")]
async fn revoke_the_first_as(world: &mut Weft, project: String) {
    revoke_first(world, &project).await;
}

#[when("someone else opens the first share link in a browser")]
async fn someone_else_opens_the_first(world: &mut Weft) {
    let made = share_links_made(world);
    let link = share_link_of(made.first().expect("no `weft share` ran"));
    world.browser = None;
    open_as(world, &link, None, Vec::new()).await;
}

#[when("someone else opens the share link in a browser")]
async fn someone_else_opens_the_last(world: &mut Weft) {
    let made = share_links_made(world);
    let link = share_link_of(made.last().expect("no `weft share` ran"));
    world.browser = None;
    open_as(world, &link, None, Vec::new()).await;
}

#[then("it prints the first share link's id")]
fn prints_the_first_id(world: &mut Weft) {
    let id = first_id(world);
    assert!(world.last().stdout.contains(&id), "stdout lacks {id}: {}", world.last().stdout);
}

#[then(expr = "`weft activity` prints {string}")]
async fn the_activity_prints(world: &mut Weft, text: String) {
    let outcome = weft(world, "weft activity", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.stdout.contains(&text), "{text:?} in:\n{}", outcome.stdout);
}

#[then(regex = r#"^`(weft logs [^`]+)` names the first share link from "([^"]+)"$"#)]
async fn the_logs_name_the_first(world: &mut Weft, command: String, process: String) {
    let said = format!("allowed share link {}", first_id(world));
    the_logs_show(world, command, said, process).await;
}
