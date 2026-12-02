//! `access-policy.feature`: a project's own policy, set with `weft access` and checked by the router.

use cucumber::when;

use super::preview_sign_in::open_as;
use crate::world::Weft;

#[when(regex = r#"^(\S+) of the GitHub org (\S+) opens "([^"]+)" and signs in with GitHub$"#)]
async fn an_org_member_opens(world: &mut Weft, login: String, org: String, target: String) {
    open_as(world, &target, Some(login), vec![org]).await;
}
