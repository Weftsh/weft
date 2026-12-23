//! `access-policy.feature`: a project's own policy, set with `weft access` and checked by the router.

use cucumber::{given, then, when};
use weft_domain::{AccessPolicy, Grantee, TeamId};

use super::preview_sign_in::open_as;
use crate::world::Weft;

/// Written to the store: each is one `weft access allow`, and the scenario is about the ones after them. The team's
/// members, whom a new project lets in, are one of them.
#[given(regex = r"^(\S+)'s access policy names (\d+)$")]
async fn the_policy_names(world: &mut Weft, project: String, count: usize) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let fill = |policy: &mut AccessPolicy| {
        for n in 1..count {
            policy.allow(&Grantee::User(format!("person-{n}")));
        }
    };
    let changed = state.projects().change_access(&TeamId::first(), &project, fill).await.unwrap();
    assert_eq!(changed.access.grantees().len(), count);
}

#[when(regex = r#"^(\S+) of the GitHub org (\S+) opens "([^"]+)" and signs in with GitHub$"#)]
async fn an_org_member_opens(world: &mut Weft, login: String, org: String, target: String) {
    open_as(world, &target, Some(login), vec![org]).await;
}

#[given(regex = r#"^(\S+) of the GitHub org (\S+) opened "([^"]+)" and signed in with GitHub$"#)]
async fn an_org_member_opened(world: &mut Weft, login: String, org: String, target: String) {
    let page = open_as(world, &target, Some(login), vec![org]).await;
    assert!(page.status == 200 && page.via_github, "{page:?}");
}

/// GitHub drops them from the organisation, and tells nobody: it lists them without it from now on.
#[when(regex = r"^(\S+) leaves the GitHub org (\S+)$")]
fn leaves_the_org(world: &mut Weft, login: String, org: String) {
    world.orgs.entry(login).or_default().retain(|o| *o != org);
}

/// The browser opens it again; should it be sent to GitHub, GitHub knows them and sends it straight back, with
/// their organisations as they are now.
#[when(regex = r#"^(\S+) opens "([^"]+)" again, still signed in to GitHub$"#)]
async fn opens_again_signed_in_to_github(world: &mut Weft, login: String, target: String) {
    let orgs = world.orgs.get(&login).cloned().unwrap_or_default();
    open_as(world, &target, Some(login), orgs).await;
}

#[then("the browser went through GitHub on the way")]
fn went_through_github(world: &mut Weft) {
    let page = world.page.as_ref().expect("no browser was used");
    assert!(page.via_github, "{page:?}");
}

#[then("the browser did not go through GitHub")]
fn did_not_go_through_github(world: &mut Weft) {
    let page = world.page.as_ref().expect("no browser was used");
    assert!(!page.via_github, "{page:?}");
}

/// What each `weft share` in this scenario printed, in the order they ran.
pub(crate) fn share_links_made(world: &Weft) -> Vec<String> {
    world
        .history
        .iter()
        .filter(|(command, _)| command.starts_with("weft share "))
        .map(|(_, outcome)| outcome.stdout.clone())
        .collect()
}

/// The link a `weft share` printed, as the scenario's browser opens it (over plain HTTP).
pub(crate) fn share_link_of(printed: &str) -> String {
    let url = printed.lines().next().unwrap_or_default().trim().to_owned();
    url.strip_prefix("https://").expect("a share link is an https:// address").to_owned()
}

/// The link the last `weft share` printed.
fn share_link(world: &Weft) -> String {
    share_link_of(share_links_made(world).last().expect("no `weft share` ran"))
}

#[given("someone opened the share link in a browser")]
#[when("someone opens the share link in a browser")]
async fn opens_the_share_link(world: &mut Weft) {
    let link = share_link(world);
    open_as(world, &link, None, Vec::new()).await;
}

#[when(regex = r"^(\d+) days pass$")]
fn days_pass(world: &mut Weft, days: u64) {
    let clock = world.clock.as_ref().expect("the control plane is not running");
    clock.advance(std::time::Duration::from_secs(days * 24 * 3600));
}
