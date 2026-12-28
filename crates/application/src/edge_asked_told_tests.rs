//! The team reads of every address Weft gave back, whatever failed as it did, and never of one that is still there
//! (`specs/tla/EdgeAsked.tla`, `GivenBackIsTold`, `SaidOnlyOfOneGone` and `ToldOnlyOfOneLeft`).

use super::*;

const GIVEN: &str = "gave 95.217.0.50 back to hetzner";
const STILL: &str = "hetzner still holds 95.217.0.50, made for an edge that did not come on";

impl World {
    /// An address left over in an account that no server keeps connected.
    fn left_over(error: &ProviderError) -> Self {
        let world = Self::new(&[8192]);
        world.left_with(error);
        world.forget_server();
        world
    }

    fn forget_server(&self) {
        block_on(self.clouds.forget(&self.team, &self.id(0))).unwrap();
    }

    fn entries_fail(&self, failing: bool) {
        self.activity.refuse_for(&if failing {
            self.team.clone()
        } else {
            TeamId::parse("another").unwrap()
        });
    }

    fn disconnect(&self) -> Result<(), CloudError> {
        block_on(self.edge().disconnect(&self.cloud, CloudKind::Hetzner))
    }

    /// Connects the account that `other` stands for in place of the one Weft made the address in.
    fn replace(&self, other: &FakeCloud) -> Result<(), CloudError> {
        let asked = AccountAsked {
            region: "fra1",
            max_servers: "5",
            token: "other-token",
            size: None,
            leave_servers: true,
        };
        let both = CloudAccounts(vec![&self.cloud, other]);
        block_on(self.edge().connect(&both, CloudKind::Hetzner, &asked)).map(|_| ())
    }

    /// Connects the same account again, with another limit and without leaving anything.
    fn connect_same(&self) -> Result<(), CloudError> {
        let asked = AccountAsked {
            region: "fra1",
            max_servers: "7",
            token: "provider-token",
            size: None,
            leave_servers: false,
        };
        block_on(self.edge().connect(&self.cloud, CloudKind::Hetzner, &asked)).map(|_| ())
    }

    /// An address left over, asked for a second after its account was connected, and a leaving of that account cut off.
    fn cut_off() -> Self {
        let world = Self::new(&[8192]);
        world.clock.advance(Duration::from_secs(1));
        world.left_with(&timed_out());
        world.forget_server();
        world.cut_a_leaving_off();
        world.cloud.keep_addresses(None);
        world
    }

    /// A leaving cut off once it had marked the address: the caller hung up, or the control plane stopped, as the
    /// provider was asked.
    fn cut_a_leaving_off(&self) {
        let edge = self.edge();
        let never = std::future::pending::<Result<(), CloudError>>();
        let mut leaving = Box::pin(edge.leaving(&self.cloud, CloudKind::Hetzner, never));
        assert!(
            leaving.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending()
        );
        drop(leaving);
        assert_eq!(self.asked()[0].giving, Giving::Left);
    }

    fn why(&self) -> String {
        block_on(self.activity.recent_by(&self.team, EDGE, 1)).unwrap().remove(0).why
    }

    /// Each way to leave the account: disconnected, and replaced by another, with what Weft then asks.
    fn leave(&self, replaced: bool, other: &FakeCloud) -> Result<(), CloudError> {
        if replaced { self.replace(other) } else { self.disconnect() }
    }
}

fn another_account() -> FakeCloud {
    FakeCloud::for_token("other-token").numbered_after(100)
}

#[test]
fn an_address_is_not_given_back_until_it_is_kept_that_weft_does_so() {
    let world = World::new(&[8192]);
    world.cloud.lose_next_address();
    world.enable().unwrap_err();
    world.clock.advance(TEN_MINUTES);
    world.servers.fail_made_addresses(true);
    let refused = block_on(world.edge().settle(&world.cloud, &world.asked()[0]));
    assert!(matches!(refused, Err(EdgeError::Unavailable(_))), "{refused:?}");
    assert_eq!(world.billed(), ["95.217.0.50"], "nothing would say that it was Weft");
    world.servers.fail_made_addresses(false);
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
}

/// The provider took it back and its answer was lost: in a look, and as the edge it was made for was refused.
#[test]
fn an_address_taken_back_without_an_answer_is_told_by_the_next_look() {
    for looked in [true, false] {
        let world = World::new(&[8192]);
        world.left_with(&timed_out());
        world.clock.advance(Duration::from_secs(5 * 60));
        if looked {
            assert!(world.settle(&world.cloud).is_empty(), "not said before ten minutes");
        }
        world.cloud.keep_addresses(None);
        let id = world.cloud.addresses()[0].id.clone();
        block_on(world.cloud.delete_address("provider-token", &id)).unwrap();
        assert_eq!(world.settle(&world.cloud), [GIVEN], "looked at before: {looked}");
        assert!(world.asked().is_empty());
    }
}

/// The team was told that it is still there, by the look whose answer was lost: that Weft asked is kept all the same.
#[test]
fn an_address_told_as_still_there_is_told_as_given_back_once_it_is_gone() {
    let world = World::new(&[8192]);
    world.cloud.lose_next_address();
    world.enable().unwrap_err();
    world.clock.advance(TEN_MINUTES);
    world.cloud.keep_addresses(Some(timed_out()));
    let name = world.asked()[0].label.clone();
    let may = format!("hetzner may hold an address Weft asked for and does not use, named {name}");
    assert_eq!(world.settle(&world.cloud), [may]);
    world.cloud.keep_addresses(None);
    let id = world.cloud.addresses()[0].id.clone();
    block_on(world.cloud.delete_address("provider-token", &id)).unwrap();
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
}

/// Weft never asked for it to be taken back: its going is a person's doing, and nothing of Weft's to tell.
#[test]
fn an_address_a_person_deleted_is_not_said_to_be_given_back() {
    let world = World::new(&[8192]);
    let made = block_on(world.cloud.create_address("provider-token", "fra1", "weft-edge-1")).unwrap();
    let asked = EdgeAsked {
        team: world.team.clone(),
        cloud: CloudKind::Hetzner,
        label: "weft-edge-1".to_owned(),
        at: world.clock.now(),
        before: Vec::new(),
        made: Some((made.id.clone(), made.address)),
        told: false,
        giving: Giving::No,
    };
    block_on(world.servers.ask_address(&asked)).unwrap();
    block_on(world.cloud.delete_address("provider-token", &made.id)).unwrap();
    world.clock.advance(TEN_MINUTES);
    assert!(world.settle(&world.cloud).is_empty() && world.asked().is_empty());
}

#[test]
fn an_address_given_back_as_its_account_is_left_is_told_by_a_later_look() {
    for replaced in [false, true] {
        let (world, other) = (World::left_over(&timed_out()), another_account());
        world.cloud.keep_addresses(None);
        world.entries_fail(true);
        world.leave(replaced, &other).unwrap_err();
        assert!(world.billed().is_empty(), "given back with the token that was about to go");
        world.entries_fail(false);
        assert_eq!(world.settle(&other), [GIVEN], "replaced: {replaced}");
        assert!(world.settle(&other).is_empty() && world.asked().is_empty(), "said once");
        assert!(world.alerts().is_empty(), "nobody has anything to do about it");
    }
}

/// A look with another account's token finds no such address, and one with none cannot look.
#[test]
fn an_address_that_may_still_be_in_an_account_that_was_left_is_never_said_to_be_given_back() {
    for replaced in [false, true] {
        let (world, other) = (World::left_over(&timed_out()), another_account());
        world.entries_fail(true);
        world.leave(replaced, &other).unwrap_err();
        world.entries_fail(false);
        assert_eq!(world.billed(), ["95.217.0.50"]);
        assert_eq!(world.settle(&other), [STILL], "replaced: {replaced}");
        let why = world.why();
        let end = "Weft holds that account's token no more: if the address is there, delete it in hetzner's console";
        assert!(why.ends_with(end), "{why}");
        assert!(world.settle(&other).is_empty() && world.asked().is_empty(), "said once, and forgotten");
    }
}

/// It is the last chance to give any of them back.
#[test]
fn an_entry_that_cannot_be_written_keeps_no_other_address_from_being_given_back() {
    let (world, other) = (World::new(&[8192]), another_account());
    world.left_with(&timed_out());
    world.enable().unwrap_err();
    assert_eq!(world.billed(), ["95.217.0.50", "95.217.0.51"]);
    world.forget_server();
    world.cloud.keep_addresses(None);
    world.entries_fail(true);
    world.replace(&other).unwrap_err();
    assert!(world.billed().is_empty(), "{:?}", world.billed());
    world.entries_fail(false);
    assert_eq!(world.settle(&other), [GIVEN, "gave 95.217.0.51 back to hetzner"]);
}

/// Its servers keep an account connected: Weft goes on looking for the address with the token it still holds.
#[test]
fn an_account_that_is_kept_after_all_gives_the_address_back() {
    let world = World::new(&[8192]);
    world.left_with(&timed_out());
    let before = world.asked();
    assert_eq!(world.disconnect(), Err(CloudError::HasServers("hetzner")));
    assert_eq!(world.asked(), before);
    world.cloud.keep_addresses(None);
    world.clock.advance(TEN_MINUTES);
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
}

/// The store disconnected the account and its answer was lost: what was asked of it stays marked as left.
#[test]
fn an_account_that_went_without_an_answer_is_not_taken_for_kept() {
    let world = World::left_over(&timed_out());
    let edge = world.edge();
    let lost = async {
        edge.cloud().disconnect(CloudKind::Hetzner).await?;
        Err::<(), _>(CloudError::Unavailable("no answer".to_owned()))
    };
    block_on(edge.leaving(&world.cloud, CloudKind::Hetzner, lost)).unwrap_err();
    assert_eq!(world.settle(&another_account()), [STILL]);
    assert!(world.asked().is_empty());
}

/// The control plane stopped as the account was left, and the account that is there now is left as well.
#[test]
fn an_account_left_again_asks_nothing_about_an_address_of_the_one_before() {
    let (world, other) = (World::left_over(&timed_out()), another_account());
    let left = EdgeAsked { giving: Giving::Left, ..world.asked().remove(0) };
    let given = EdgeAsked { label: "weft-edge-9".to_owned(), giving: Giving::Given, ..left.clone() };
    for asked in [&left, &given] {
        block_on(world.servers.ask_address(asked)).unwrap();
    }
    world.replace(&other).unwrap();
    let said: Vec<_> = block_on(world.activity.recent_by(&world.team, EDGE, 9)).unwrap();
    assert_eq!(
        said.iter().map(|entry| entry.what.as_str()).collect::<Vec<_>>(),
        [STILL, GIVEN],
        "the newest first"
    );
    assert!(world.asked().is_empty());
}

/// An address of an account left before is no reason to refuse the token of the next.
#[test]
fn an_address_of_an_account_that_was_left_is_not_looked_for_with_the_next_token() {
    let world = World::left_over(&timed_out());
    world.entries_fail(true);
    world.disconnect().unwrap_err();
    let other = another_account();
    let asked = AccountAsked {
        region: "fra1",
        max_servers: "5",
        token: "other-token",
        size: None,
        leave_servers: false,
    };
    block_on(world.edge().connect(&other, CloudKind::Hetzner, &asked)).unwrap();
}

/// The team was told that Weft held the account's token no more, and to delete the address by hand, while the account was
/// still connected (`ToldOnlyOfOneLeft`).
#[test]
fn a_leaving_cut_off_before_the_account_was_left_leaves_the_address_to_the_next_look() {
    let world = World::cut_off();
    assert!(world.settle(&world.cloud).is_empty(), "its edge may be being recorded");
    assert_eq!(world.asked().len(), 1, "kept until it settles");
    world.clock.advance(TEN_MINUTES);
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
    assert!(world.billed().is_empty() && world.asked().is_empty() && world.alerts().is_empty());
}

/// The person tries again before any look: this leaving has the last chance to give the address back.
#[test]
fn an_account_left_again_after_a_leaving_cut_off_gives_the_address_back() {
    for replaced in [false, true] {
        let (world, other) = (World::cut_off(), another_account());
        world.clock.advance(Duration::from_secs(1));
        world.leave(replaced, &other).unwrap();
        assert!(world.billed().is_empty(), "with the token being left, replaced: {replaced}");
        assert!(world.asked().is_empty() && world.alerts().is_empty());
        assert!(world.why().contains("was billed until now"), "{}", world.why());
    }
}

/// Connecting makes the account's time anew, before or after the leaving that was cut off: the mark is still no proof that
/// it was left, and Weft holds a token that gives the address back (`ToldOnlyOfOneLeft`).
#[test]
fn an_account_connected_again_beside_a_leaving_cut_off_gives_the_address_back() {
    for connected_first in [false, true] {
        let world = if connected_first { World::left_over(&timed_out()) } else { World::cut_off() };
        world.clock.advance(Duration::from_secs(1));
        world.connect_same().unwrap();
        if connected_first {
            world.clock.advance(Duration::from_secs(1));
            world.cut_a_leaving_off();
            world.cloud.keep_addresses(None);
        }
        world.clock.advance(TEN_MINUTES);
        assert_eq!(world.settle(&world.cloud), [GIVEN], "connected first: {connected_first}");
        assert!(world.billed().is_empty() && world.asked().is_empty() && world.alerts().is_empty());
    }
}

/// Nothing would say afterwards that the account was not left.
#[test]
fn an_account_is_not_connected_again_until_it_is_kept_that_it_was_not_left() {
    let world = World::cut_off();
    let accounts = || block_on(world.clouds.accounts(&world.team)).unwrap();
    let (before, asked) = (accounts(), world.asked());
    world.clock.advance(Duration::from_secs(1));
    world.servers.fail_made_addresses(true);
    let refused = world.connect_same();
    assert!(matches!(refused, Err(CloudError::Unavailable(_))), "{refused:?}");
    assert_eq!((accounts(), world.asked()), (before, asked), "its token and its time as they were");
    world.servers.fail_made_addresses(false);
    world.connect_same().unwrap();
    world.clock.advance(TEN_MINUTES);
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
}

/// The team was told that Weft held the account's token no more, though it was the same account (`ToldOnlyOfOneLeft`).
#[test]
fn an_address_without_an_id_is_given_back_once_its_account_is_connected_again_after_a_leaving_cut_off() {
    let world = World::new(&[8192]);
    world.clock.advance(Duration::from_secs(1));
    world.cloud.lose_next_address();
    world.enable().unwrap_err();
    world.forget_server();
    world.cut_a_leaving_off();
    world.clock.advance(Duration::from_secs(1));
    world.connect_same().unwrap();
    assert!(world.settle(&world.cloud).is_empty(), "the call may still act");
    world.clock.advance(TEN_MINUTES);
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
    assert!(world.billed().is_empty() && world.asked().is_empty() && world.alerts().is_empty());
}

/// The new token does not see the address, which the account it would replace still holds.
#[test]
fn a_token_that_does_not_see_the_address_of_a_leaving_cut_off_is_refused() {
    let (world, other) = (World::cut_off(), another_account());
    let asked = AccountAsked {
        region: "fra1",
        max_servers: "5",
        token: "other-token",
        size: None,
        leave_servers: false,
    };
    let both = CloudAccounts(vec![&world.cloud, &other]);
    let refused = block_on(world.edge().connect(&both, CloudKind::Hetzner, &asked)).unwrap_err();
    let unseen = vec!["the edge address 95.217.0.50".to_owned()];
    assert_eq!(refused, CloudError::AnotherAccount { kind: "hetzner", unseen });
}

/// The account was left after all, and another is there by the time of the look: its token is asked nothing.
#[test]
fn an_address_marked_before_another_account_took_the_place_is_told_and_not_looked_for() {
    let (world, other) = (World::cut_off(), another_account());
    world.clock.advance(TEN_MINUTES);
    let edge = world.edge();
    block_on(edge.cloud().disconnect(CloudKind::Hetzner)).unwrap();
    block_on(edge.cloud().connect(&other, CloudKind::Hetzner, "fra1", "5", "other-token")).unwrap();
    assert_eq!(world.settle(&other), [STILL]);
    assert!(world.asked().is_empty());
}

#[test]
fn nothing_is_told_of_an_address_while_the_store_cannot_say_which_account_is_there() {
    let world = World::cut_off();
    world.clock.advance(TEN_MINUTES);
    let kept = world.asked();
    world.clouds.fail_accounts(true);
    let looked = block_on(world.edge().settle(&world.cloud, &kept[0]));
    assert!(matches!(looked, Err(EdgeError::Clouds(CloudError::Unavailable(_)))), "{looked:?}");
    assert_eq!((world.asked(), world.alerts()), (kept, Vec::new()));
    world.clouds.fail_accounts(false);
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
}

#[path = "edge_asked_another_tests.rs"]
mod another;
