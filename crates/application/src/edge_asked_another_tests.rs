//! Another account connected in the place of one that was asked for an address and whose answer was lost, with nothing
//! left behind: the new account not showing the address was taken for proof that it was never made, and the first went on
//! billing it with nobody told (#1703; `specs/tla/EdgeAsked.tla`, `NoneLeftBilled` and `must-fail-elsewhere`).

use super::*;

/// The words that are true only once Weft has no token for the account.
const NO_TOKEN: &str = "holds that account's token no more";

impl World {
    /// The answer for the address was lost, with nothing else of Weft's in the account.
    fn unanswered() -> Self {
        let world = Self::new(&[8192]);
        world.confirm_an_address();
        world.clock.advance(Duration::from_secs(1));
        world.cloud.lose_next_address();
        world.enable().unwrap_err();
        world.forget_server();
        world.clock.advance(Duration::from_secs(1));
        world
    }

    /// Connects the account `token` opens without saying that anything is left behind.
    fn connect_with(&self, provider: &impl ComputeProvider, token: &str) -> Result<(), CloudError> {
        let asked =
            AccountAsked { region: "fra1", max_servers: "5", token, size: None, leave_servers: false };
        block_on(self.edge().connect(provider, CloudKind::Hetzner, &asked)).map(|_| ())
    }

    /// What the team is told of the address without an id.
    fn may(&self) -> String {
        let name = &self.asked()[0].label;
        format!("hetzner may hold an address Weft asked for and does not use, named {name}")
    }
}

#[test]
fn an_address_without_an_id_is_told_of_once_another_account_is_connected() {
    for old_answers in [true, false] {
        let (world, other) = (World::unanswered(), another_account());
        let may = world.may();
        if old_answers {
            world.connect_with(&CloudAccounts(vec![&world.cloud, &other]), "other-token").unwrap();
        } else {
            world.connect_with(&other, "other-token").unwrap();
        }
        assert!(world.settle(&other).is_empty(), "the call may still act");
        world.clock.advance(TEN_MINUTES);
        assert_eq!(world.settle(&other), [may.as_str()], "the old token answers: {old_answers}");
        assert_eq!(world.alerts(), [may], "and mailed");
        let why = world.why();
        assert!(why.contains("may be another account than the one Weft asked"), "{why}");
        assert!(!why.contains(NO_TOKEN), "nothing shows that it is another: {why}");
        assert_eq!(world.billed(), ["95.217.0.50"]);
        assert!(world.settle(&other).is_empty() && world.asked().is_empty(), "said once");
    }
}

/// The call that was given up makes the address after the other account took the place.
#[test]
fn an_address_made_after_another_account_was_connected_is_told_of() {
    let (world, other) = (World::unanswered(), another_account());
    let made = world.cloud.addresses()[0].id.clone();
    block_on(world.cloud.delete_address("provider-token", &made)).unwrap();
    let may = world.may();
    world.connect_with(&CloudAccounts(vec![&world.cloud, &other]), "other-token").unwrap();
    block_on(world.cloud.create_address("provider-token", "fra1", &world.asked()[0].label)).unwrap();
    world.clock.advance(TEN_MINUTES);
    assert_eq!(world.settle(&other), [may]);
}

#[test]
fn the_same_account_connected_again_finds_the_address_by_its_name_and_gives_it_back() {
    let world = World::unanswered();
    world.cloud.renew_token("new-token");
    world.connect_with(&world.cloud, "new-token").unwrap();
    world.clock.advance(TEN_MINUTES);
    assert_eq!(world.settle(&world.cloud), [GIVEN]);
    assert!(world.billed().is_empty() && world.asked().is_empty() && world.alerts().is_empty());
}

/// DigitalOcean's address has no name to know it by: one of a person's own in the new account is no more likely it.
#[test]
fn where_no_address_has_a_name_the_other_account_is_told_of_beside_what_this_one_shows() {
    for own in [false, true] {
        let (world, other) = (World::unanswered(), another_account());
        world.cloud.name_no_addresses();
        other.name_no_addresses();
        let may = world.may();
        world.connect_with(&other, "other-token").unwrap();
        if own {
            block_on(other.create_address("other-token", "fra1", "")).unwrap();
        }
        world.clock.advance(TEN_MINUTES);
        assert_eq!(world.settle(&other), [may]);
        let why = world.why();
        assert!(why.contains("may be another account than the one Weft asked"), "{why}");
        for address in other.addresses() {
            assert!(why.contains(&address.address.to_string()), "it may be that one too: {why}");
        }
        assert_eq!((world.billed().len(), other.addresses().len()), (1, usize::from(own)), "none is taken");
        assert!(world.asked().is_empty());
    }
}

#[test]
fn an_address_of_another_account_stays_kept_until_it_is_told_of() {
    let (world, other) = (World::unanswered(), another_account());
    let may = world.may();
    world.connect_with(&other, "other-token").unwrap();
    world.clock.advance(TEN_MINUTES);
    world.entries_fail(true);
    block_on(world.edge().settle(&other, &world.asked()[0])).unwrap_err();
    world.entries_fail(false);
    assert_eq!(world.settle(&other), [may]);
}

/// The account that took the place is left as well, before any look: its token is not the one that would show it.
#[test]
fn an_address_is_told_of_as_the_account_after_its_own_is_left() {
    for replaced in [false, true] {
        for wait in [Duration::from_secs(1), TEN_MINUTES] {
            let (world, other) = (World::unanswered(), another_account());
            let third = FakeCloud::for_token("third-token").numbered_after(200);
            let may = world.may();
            world.connect_with(&other, "other-token").unwrap();
            world.clock.advance(wait);
            let edge = world.edge();
            if replaced {
                let asked = AccountAsked {
                    region: "fra1",
                    max_servers: "5",
                    token: "third-token",
                    size: None,
                    leave_servers: true,
                };
                let both = CloudAccounts(vec![&other, &third]);
                block_on(edge.connect(&both, CloudKind::Hetzner, &asked)).unwrap();
            } else {
                block_on(edge.disconnect(&other, CloudKind::Hetzner)).unwrap();
            }
            assert_eq!(world.alerts(), [may], "replaced: {replaced}, after {wait:?}");
            assert!(world.asked().is_empty());
        }
    }
}

/// The mark of a leaving takes the place of the time that says that another account was connected since.
#[test]
fn an_address_is_told_of_after_a_leaving_of_the_other_account_was_cut_off() {
    let (world, other) = (World::unanswered(), another_account());
    let may = world.may();
    world.connect_with(&other, "other-token").unwrap();
    world.clock.advance(Duration::from_secs(1));
    world.cut_a_leaving_off();
    world.clock.advance(TEN_MINUTES);
    assert_eq!(world.settle(&other), [may]);
    assert!(!world.why().contains(NO_TOKEN), "it is still connected: {}", world.why());
}
