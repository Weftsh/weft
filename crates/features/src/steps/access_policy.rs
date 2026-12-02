//! `access-policy.feature`: a project's own policy, set with `weft access` and checked by the router.

use cucumber::{given, when};

use super::preview_sign_in::open_as;
use crate::world::Weft;

#[when(regex = r#"^(\S+) of the GitHub org (\S+) opens "([^"]+)" and signs in with GitHub$"#)]
async fn an_org_member_opens(world: &mut Weft, login: String, org: String, target: String) {
    open_as(world, &target, Some(login), vec![org]).await;
}

/// The link the last `weft share` printed, as the scenario's browser opens it (over plain HTTP).
fn share_link(world: &Weft) -> String {
    let printed = world
        .history
        .iter()
        .rev()
        .find(|(command, _)| command.starts_with("weft share"))
        .map(|(_, outcome)| outcome.stdout.clone())
        .expect("no `weft share` ran");
    let url = printed.lines().next().unwrap_or_default().trim().to_owned();
    url.strip_prefix("https://").expect("a share link is an https:// address").to_owned()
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
