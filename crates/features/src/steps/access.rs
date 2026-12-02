//! `preview-access.feature`: the router's decision, access first and lifecycle second.

use std::collections::BTreeSet;

use cucumber::{given, then, when};
use weft_domain::lifecycle::next;
use weft_domain::{
    AccessPolicy, AppState, Environment, GitHubIdentity, LifecycleEvent, ProjectId, RouterAction, Timestamp,
    TokenScope, Visitor, decide, route,
};

use crate::world::Weft;

fn project() -> ProjectId {
    ProjectId::parse("prj_preview").unwrap()
}

#[given(expr = "a frozen preview whose project allows the GitHub org {string}")]
fn a_frozen_preview(world: &mut Weft, org: String) {
    world.policy = Some(AccessPolicy { github_orgs: BTreeSet::from([org]), ..AccessPolicy::default() });
    world.app = Some(AppState::Frozen);
}

#[given("a project that protects production and accepts bypass tokens")]
fn a_protected_project(world: &mut Weft) {
    world.policy =
        Some(AccessPolicy { protect_production: true, bypass_tokens: true, ..AccessPolicy::default() });
    world.app = Some(AppState::Running);
}

#[when(expr = "{string} from the GitHub org {string} opens it")]
fn a_person_opens_it(world: &mut Weft, login: String, org: String) {
    let identity =
        GitHubIdentity { login, orgs: BTreeSet::from([org]), teams: BTreeSet::new(), team_member: false };
    open(world, Environment::Preview, &Visitor::GitHub(identity));
}

#[when("someone who is not signed in opens it")]
fn an_anonymous_visitor_opens_it(world: &mut Weft) {
    open(world, Environment::Preview, &Visitor::Anonymous);
}

#[when("a bypass token scoped to previews opens production")]
fn a_previews_token_opens_production(world: &mut Weft) {
    open(
        world,
        Environment::Production,
        &Visitor::BypassToken { project: project(), scope: TokenScope::Previews },
    );
}

/// One request through the router's decision; a wake moves the app to `Waking`, as the agent would.
fn open(world: &mut Weft, environment: Environment, visitor: &Visitor) {
    let policy = world.policy.as_ref().expect("no project in this scenario");
    let state = world.app.expect("no app in this scenario");
    let action = route(decide(policy, &project(), environment, visitor, Timestamp::from_millis(0)), state);
    if action == RouterAction::HoldAndWake {
        world.app = Some(next(state, LifecycleEvent::RequestArrived).unwrap());
    }
    world.action = Some(action);
}

#[then("they get 403")]
fn they_get_403(world: &mut Weft) {
    assert!(matches!(world.action, Some(RouterAction::Forbidden(_))), "{:?}", world.action);
}

#[then("the app stays frozen")]
fn the_app_stays_frozen(world: &mut Weft) {
    assert_eq!(world.app, Some(AppState::Frozen));
}

#[then("the request is held while the app wakes")]
fn the_request_is_held(world: &mut Weft) {
    assert_eq!((world.action, world.app), (Some(RouterAction::HoldAndWake), Some(AppState::Waking)));
}

#[then("they are sent to sign in")]
fn they_are_sent_to_sign_in(world: &mut Weft) {
    assert_eq!(world.action, Some(RouterAction::RedirectToSignIn));
}
