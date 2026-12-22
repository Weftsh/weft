//! Being asked onto a team, on the fakes.

use weft_testkit::block_on;

use super::*;
use crate::SessionCaller;
use crate::accounts::tests::{World, acts_for, octocat};

fn alice() -> Caller {
    Caller::Member(GitHubLogin::parse("alice").unwrap())
}

fn hers() -> TeamId {
    TeamId::parse("team_gh_alice").unwrap()
}

fn added(new: bool, invited: bool) -> Added {
    Added { login: octocat().login, new, invited }
}

/// The attack: anyone with a team of their own adds a login that has not signed up, and whoever it is would have acted
/// for that team from their first sign-in on, with everything they put there its founder's too.
#[test]
fn open_to_sign_up_someone_a_member_adds_acts_for_nobody_until_they_have_said() {
    let world = World::open_to_sign_up();
    let accounts = world.accounts();
    let add = || block_on(accounts.add_or_invite(&hers(), "octocat", &alice())).unwrap();
    assert_eq!((add(), add()), (added(true, true), added(false, true)), "asked, and once");
    assert_eq!(block_on(accounts.members(&hers())).unwrap(), []);
    let Err(AccountError::Invited(asked)) = acts_for(&world, &octocat()) else { panic!("not asked") };
    assert_eq!((asked.team, asked.by.as_str()), (hers(), "alice"));
    let session = block_on(accounts.sign_in(octocat())).unwrap();
    let caller = block_on(accounts.session_caller(&session)).unwrap();
    assert!(matches!(caller, SessionCaller::Invited(_)), "{caller:?}");
    assert!(!block_on(accounts.is_member(&hers(), &octocat().account())).unwrap(), "nor opens its previews");
    // Yes: on it, as anyone added was.
    assert!(block_on(accounts.join(&octocat().account(), &hers())).unwrap().is_some());
    assert_eq!(acts_for(&world, &octocat()), Ok(Some(hers())));
    assert_eq!(add(), added(false, false), "a member already");
}

#[test]
fn someone_asked_onto_a_team_may_start_their_own_and_say_yes_later() {
    let world = World::open_to_sign_up();
    let accounts = world.accounts();
    block_on(accounts.add_or_invite(&hers(), "octocat", &alice())).unwrap();
    let own = block_on(accounts.found(&octocat())).unwrap().team;
    assert_eq!(own.as_str(), "team_gh_octocat");
    assert_eq!(acts_for(&world, &octocat()), Ok(Some(own.clone())));
    world.clock.advance(std::time::Duration::from_secs(1));
    let account = octocat().account();
    assert!(block_on(accounts.join(&account, &hers())).unwrap().is_some());
    assert!(block_on(accounts.is_member(&hers(), &account)).unwrap(), "she opens alice's previews now");
    assert_eq!(acts_for(&world, &octocat()), Ok(Some(own)), "and goes on acting for her own team");
    assert_eq!(block_on(accounts.join(&account, &hers())), Ok(None), "asked no more");
}

#[test]
fn added_is_a_member_at_once_by_the_operator_and_wherever_sign_up_is_closed() {
    for (world, by) in [(World::open_to_sign_up(), Caller::Operator), (World::new(), alice())] {
        let accounts = world.accounts();
        assert_eq!(block_on(accounts.add_or_invite(&hers(), "octocat", &by)), Ok(added(true, false)));
        assert_eq!(acts_for(&world, &octocat()), Ok(Some(hers())));
    }
}

#[test]
fn founds_no_team_where_sign_up_is_closed_nor_a_second_one() {
    let world = World::new();
    assert_eq!(block_on(world.accounts().found(&octocat())), Err(AccountError::NotAMember(octocat().login)),);
    let world = World::open_to_sign_up();
    let first = block_on(world.accounts().found(&octocat())).unwrap();
    assert_eq!(block_on(world.accounts().found(&octocat())), Ok(first));
}
