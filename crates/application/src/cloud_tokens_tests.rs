//! A new token for an account: kept only where it opens the one Weft's servers and edge address stand in, as each
//! would otherwise be called gone on the provider's "no such server" and go on being billed where it stands.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use weft_adapter_fakes::CloudAccounts;

use super::*;
use crate::cloud_tokens::AccountAsked;

/// Another project of the same person's, opened by a token of its own.
fn another() -> FakeCloud {
    FakeCloud::for_token("other-token").numbered_after(100)
}

fn asked(token: &str) -> AccountAsked<'_> {
    AccountAsked { region: "fra1", max_servers: "5", token, size: None, leave_servers: false }
}

impl World {
    fn connect_again(
        &self,
        provider: &impl ComputeProvider,
        asked: &AccountAsked<'_>,
    ) -> Result<(), CloudError> {
        block_on(self.edge().connect(provider, CloudKind::Hetzner, asked)).map(|_| ())
    }

    fn ask_for_one(&self) -> Result<(), CloudError> {
        let edge = self.edge();
        let (clouds, release) = (edge.cloud(), test_release());
        block_on(clouds.create_server(&self.cloud, CloudKind::Hetzner, &release, None)).map(|_| ())
    }

    fn token_kept(&self) -> String {
        block_on(self.edge().cloud().account(CloudKind::Hetzner)).unwrap().1
    }

    fn removed_by_hand(&self, nth: usize) {
        let machine = self.made()[nth].machine.clone().unwrap();
        block_on(self.cloud.destroy("provider-token", &machine)).unwrap();
    }
}

fn unseen(names: &[&str]) -> Result<(), CloudError> {
    let unseen = names.iter().map(|name| (*name).to_owned()).collect();
    Err(CloudError::AnotherAccount { kind: "hetzner", unseen })
}

#[test]
fn refuses_a_token_of_another_account_while_servers_stand_in_this_one() {
    let world = World::new(&[4096, 4096]);
    let (first, second) = (world.id(0), world.id(1));
    let other = another();
    let refused = world.connect_again(&CloudAccounts(vec![&world.cloud, &other]), &asked("other-token"));
    assert_eq!(
        refused,
        unseen(&[first.as_str(), second.as_str()]),
        "both machines would be billed for nobody"
    );
    let said = refused.unwrap_err().to_string();
    assert!(
        said.starts_with(&format!("this token does not see {first} and {second}, which Weft made")),
        "{said}"
    );
    assert!(said.contains("connect all the same (`weft clouds connect --leave-servers`)"), "{said}");
    assert_eq!(world.token_kept(), "provider-token", "the token that removes them is kept");
    // The old token having run out makes no difference: nothing Weft made is seen.
    assert_eq!(
        world.connect_again(&other, &asked("other-token")),
        unseen(&[first.as_str(), second.as_str()])
    );
    block_on(world.edge().cloud().destroy_server(&world.cloud, &world.made()[0])).unwrap();
    assert_eq!(block_on(world.cloud.list("provider-token", "weft")).unwrap().len(), 1, "and it still does");
}

#[test]
fn refuses_a_token_that_does_not_see_the_edge_address() {
    let world = World::new(&[]);
    let made = block_on(world.cloud.create_address("provider-token", "fra1", "weft-edge")).unwrap();
    let record = EdgeRecord {
        team: world.team.clone(),
        cloud: CloudKind::Hetzner,
        address_id: made.id,
        address: made.address,
        region: None,
        holder: None,
        standby: None,
        routes: Default::default(),
        revision: 0,
        since: world.clock.now(),
        ending: None,
        names_left: None,
        read_at: None,
    };
    block_on(world.servers.start_edge(&record)).unwrap();
    let other = another();
    let refused = world.connect_again(&other, &asked("other-token"));
    assert_eq!(refused, unseen(&["the edge address 95.217.0.50"]), "it would be billed for ever");
    assert_eq!(world.token_kept(), "provider-token");
}

/// What an account asked for wrongly is told waits for nothing of the team's, nor does it keep anything of it waiting.
#[test]
fn says_what_is_wrong_with_an_account_without_the_teams_edge_lock() {
    let world = World::new(&[]);
    let held = block_on(world.servers.lock_edge(&world.team)).unwrap();
    let edge = world.edge();
    let told = |asked: AccountAsked<'_>| {
        let connect = pin!(edge.connect(&world.cloud, CloudKind::Hetzner, &asked));
        connect.poll(&mut Context::from_waker(Waker::noop())).map(|connected| connected.map(|_| ()))
    };
    let right = asked("provider-token");
    let limit = told(AccountAsked { max_servers: "0", ..right });
    assert!(matches!(limit, Poll::Ready(Err(CloudError::InvalidLimit(_)))), "{limit:?}");
    let region = told(AccountAsked { region: "not a region", ..right });
    assert!(matches!(region, Poll::Ready(Err(CloudError::InvalidRegion(_)))), "{region:?}");
    let size = told(AccountAsked { size: Some("cx 22"), ..right });
    assert!(matches!(size, Poll::Ready(Err(CloudError::InvalidSize(_)))), "{size:?}");
    let token = told(asked("nobody's"));
    assert!(matches!(token, Poll::Ready(Err(CloudError::TokenRefused { .. }))), "{token:?}");
    assert_eq!(told(right), Poll::Pending, "one that is right is kept under the lock alone");
    block_on(world.servers.unlock_edge(held));
}

/// The day a token runs out, on which a person connects again with a new one of the same account.
#[test]
fn takes_a_new_token_of_the_same_account() {
    let world = World::new(&[4096, 4096]);
    world.enable().unwrap();
    // One of them was removed at the provider by hand, which is no sign of another account.
    world.removed_by_hand(1);
    world.cloud.renew_token("new-token");
    world.connect_again(&world.cloud, &asked("new-token")).unwrap();
    assert_eq!(world.token_kept(), "new-token");
}

#[test]
fn moves_to_another_account_once_nothing_stands_in_this_one() {
    let world = World::new(&[4096]);
    world.removed_by_hand(0);
    let other = another();
    world.connect_again(&CloudAccounts(vec![&world.cloud, &other]), &asked("other-token")).unwrap();
    assert_eq!(world.token_kept(), "other-token", "the old token says itself that nothing is left");
}

/// Every server is gone and the token before has run out, so nothing can say so but the person.
#[test]
fn takes_a_token_that_sees_nothing_when_the_person_says_to_leave_the_servers() {
    let world = World::new(&[4096]);
    let other = another();
    let left = AccountAsked { leave_servers: true, ..asked("other-token") };
    assert!(world.connect_again(&other, &asked("other-token")).is_err());
    world.connect_again(&other, &left).unwrap();
    assert_eq!(world.token_kept(), "other-token");
    let wrong = AccountAsked { token: "nobody's", ..left };
    assert!(
        matches!(world.connect_again(&other, &wrong), Err(CloudError::TokenRefused { .. })),
        "still checked"
    );
}

/// A server made since the servers were left behind says nothing of those that were.
#[test]
fn a_server_it_sees_does_not_speak_for_one_that_stands_in_the_account_before() {
    let world = World::new(&[4096]);
    let other = another();
    let both = CloudAccounts(vec![&world.cloud, &other]);
    world.connect_again(&both, &AccountAsked { leave_servers: true, ..asked("other-token") }).unwrap();
    block_on(world.edge().cloud().create_server(&other, CloudKind::Hetzner, &test_release(), None)).unwrap();
    let back = world.connect_again(&both, &asked("provider-token"));
    assert_eq!(back, unseen(&[world.id(1).as_str()]), "that one's machine is billed in the other account");
}

/// A server asked for whose answer was lost, and which no list of the account shows yet.
fn unlisted() -> (World, String) {
    let world = World::new(&[]);
    world.cloud.lose_next_answer();
    world.ask_for_one().unwrap_err();
    let name = block_on(world.cloud.list("provider-token", "weft")).unwrap().remove(0).name;
    world.cloud.leave_out_of_lists(&name, u32::MAX);
    (world, name)
}

/// Neither account showed the machine, which was taken for proof that there was none while the call could still make it:
/// the next look then freed its place, and it was billed in the first account with nobody told (#1703).
#[test]
fn refuses_another_account_while_a_server_asked_for_may_still_be_made_in_this_one() {
    let ((world, name), other) = (unlisted(), another());
    let both = CloudAccounts(vec![&world.cloud, &other]);
    world.clock.advance(Duration::from_secs(4 * 60));
    let waits = |minutes| {
        Err(CloudError::NotSaidYet { kind: "hetzner", server: world.made()[0].id.to_string(), minutes })
    };
    let account = || block_on(world.edge().cloud().account(CloudKind::Hetzner)).unwrap();
    let before = account();
    let refused = world.connect_again(&both, &asked("other-token"));
    assert_eq!(refused, waits(6));
    // By those words the dashboard offers to leave the servers (`mayLeaveServers`), which is no answer to a wait.
    let said = refused.unwrap_err().to_string();
    assert!(said.contains("try again in 6 min") && !said.contains("--leave-servers"), "{said}");
    assert_eq!(account(), before, "the account stays as it was");
    // It is there after all, and stands in the account before.
    world.cloud.leave_out_of_lists(&name, 0);
    assert_eq!(world.connect_again(&both, &asked("other-token")), unseen(&[world.made()[0].id.as_str()]));
    world.cloud.leave_out_of_lists(&name, u32::MAX);
    world.clock.advance(Duration::from_secs(6 * 60));
    world.connect_again(&both, &asked("other-token")).unwrap();
    assert_eq!(world.token_kept(), "other-token", "the call can act no more, and neither shows it");
}

#[test]
fn a_server_that_may_still_be_made_keeps_nobody_who_leaves_it_in_the_account() {
    let ((world, _), other) = (unlisted(), another());
    let left = AccountAsked { leave_servers: true, ..asked("other-token") };
    world.connect_again(&other, &left).unwrap();
    assert_eq!(world.token_kept(), "other-token");
}

/// The old token shows nothing, so what the new one sees speaks for the rest, as for any server.
#[test]
fn a_new_token_is_taken_beside_a_server_that_may_still_be_made_once_the_old_one_ran_out() {
    let world = World::new(&[4096]);
    world.cloud.lose_next_answer();
    world.ask_for_one().unwrap_err();
    let machines = block_on(world.cloud.list("provider-token", "weft")).unwrap();
    let seen = weft_domain::machine_name(&world.id(0));
    let lost = machines.into_iter().find(|machine| machine.name != seen).unwrap().name;
    world.cloud.leave_out_of_lists(&lost, u32::MAX);
    world.cloud.renew_token("new-token");
    world.connect_again(&world.cloud, &asked("new-token")).unwrap();
    assert_eq!(world.token_kept(), "new-token");
}
