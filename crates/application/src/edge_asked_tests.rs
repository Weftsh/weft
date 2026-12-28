//! An address a provider made for an edge that never came on: 95.217.0.50, the first the fake makes, was billed for ever,
//! with nothing of it kept and nobody told, and turning edge mode on again made and billed a second.

use std::task::Poll;

use weft_adapter_fakes::CloudAccounts;
use weft_domain::EdgeAsked;
use weft_domain::edge_asked::Giving;

use super::*;
use crate::cloud_tokens::AccountAsked;

const TEN_MINUTES: Duration = Duration::from_secs(10 * 60);

fn timed_out() -> ProviderError {
    ProviderError::Unavailable("the request timed out".to_owned())
}

impl World {
    fn asked(&self) -> Vec<EdgeAsked> {
        block_on(self.servers.addresses_asked()).unwrap()
    }

    /// One look at everything asked for, as the control plane's loop has: what it said.
    fn settle(&self, provider: &impl ComputeProvider) -> Vec<String> {
        let look = |asked: &EdgeAsked| block_on(self.edge().settle(provider, asked)).unwrap();
        self.asked().iter().filter_map(look).map(|entry| entry.what).collect()
    }

    fn billed(&self) -> Vec<String> {
        self.cloud.addresses().into_iter().map(|address| address.address.to_string()).collect()
    }

    /// An address made for an edge that did not come on, which the provider then did not take back.
    fn left_with(&self, error: &ProviderError) -> String {
        self.cloud.fail_routing(Some(ProviderError::Rejected("the address is locked".to_owned())));
        self.cloud.keep_addresses(Some(error.clone()));
        let refused = self.enable().unwrap_err().to_string();
        assert_eq!(self.billed(), ["95.217.0.50"]);
        refused
    }
}

#[test]
fn an_address_whose_answer_was_lost_is_found_by_its_name_and_given_back() {
    let world = World::new(&[8192, 4096]);
    world.cloud.lose_next_address();
    let said = world.enable().unwrap_err().to_string();
    assert_eq!(world.billed(), ["95.217.0.50"], "made, though nobody was told so");
    let name = world.cloud.addresses()[0].label.clone().unwrap();
    assert!(said.contains(&format!("Weft looks for one named {name}, and gives it back")), "{said}");
    // The person tries again, and has their edge.
    assert_eq!(world.enable().unwrap().address.to_string(), "95.217.0.51");
    world.clock.advance(TEN_MINUTES.checked_sub(Duration::from_secs(1)).unwrap());
    assert!(world.settle(&world.cloud).is_empty(), "the call may still act");
    world.clock.advance(Duration::from_secs(1));
    assert_eq!(world.settle(&world.cloud), ["gave 95.217.0.50 back to hetzner"]);
    assert_eq!(world.billed(), ["95.217.0.51"], "the edge's own, alone");
    assert!(world.asked().is_empty());
}

#[test]
fn a_call_that_made_no_address_is_forgotten_and_a_persons_own_is_left_alone() {
    let world = World::new(&[8192]);
    block_on(world.cloud.create_address("provider-token", "fra1", "my own")).unwrap();
    world.cloud.lose_next_address();
    world.enable().unwrap_err();
    let made = world.cloud.addresses()[1].id.clone();
    block_on(world.cloud.delete_address("provider-token", &made)).unwrap();
    world.clock.advance(TEN_MINUTES);
    assert!(world.settle(&world.cloud).is_empty(), "there is nothing to say");
    assert_eq!((world.billed(), world.asked()), (vec!["95.217.0.50".to_owned()], Vec::new()));
}

/// The clean-up's own failure was dropped: the person read why the edge was refused, and nothing of the address.
#[test]
fn an_address_the_provider_does_not_take_back_is_named_and_tried_again() {
    let world = World::new(&[8192, 4096]);
    world.confirm_an_address();
    let said = world.left_with(&timed_out());
    assert!(said.contains("the address is locked"), "why it was made for nothing: {said}");
    assert!(said.contains("hetzner did not take back 95.217.0.50") && said.contains("bills"), "{said}");
    world.clock.advance(Duration::from_secs(5 * 60));
    assert!(world.settle(&world.cloud).is_empty(), "the person who asked knows");
    world.clock.advance(Duration::from_secs(5 * 60));
    let still = "hetzner still holds 95.217.0.50, made for an edge that did not come on";
    assert_eq!(world.settle(&world.cloud), [still]);
    assert!(world.settle(&world.cloud).is_empty(), "said once");
    assert_eq!(world.alerts(), [still], "and mailed");
    world.cloud.keep_addresses(None);
    assert_eq!(world.settle(&world.cloud), ["gave 95.217.0.50 back to hetzner"]);
    assert!(world.billed().is_empty() && world.asked().is_empty());
}

/// Its answer named the address, which nothing kept: later looks could only say that there may be one, and the team was
/// told that the provider had not answered.
#[test]
fn an_address_made_that_could_not_be_kept_is_given_back_at_once() {
    let world = World::new(&[8192, 4096]);
    world.cloud.name_no_addresses();
    world.servers.fail_made_addresses(true);
    let said = world.enable().unwrap_err();
    assert!(matches!(said, EdgeError::Unavailable(_)), "{said}");
    assert!(world.billed().is_empty(), "{:?}", world.billed());
    assert!(world.asked().is_empty(), "nothing is left to look for");
    // Not taken back either, it is named to the person who asked.
    world.cloud.keep_addresses(Some(timed_out()));
    let said = world.enable().unwrap_err().to_string();
    assert!(said.contains("hetzner did not take back 95.217.0.51") && said.contains("bills"), "{said}");
}

/// DigitalOcean names no Reserved IP, so nothing tells Weft's from one a person made meanwhile: neither is taken from
/// them, and they are told of the two that may be billed for nothing.
#[test]
fn where_no_address_has_a_name_the_team_is_told_which_may_be_it() {
    let world = World::empty(FakeCloud::for_token("provider-token"));
    world.cloud.name_no_addresses();
    world.confirm_an_address();
    let (edge, kind) = (world.edge(), CloudKind::DigitalOcean);
    block_on(edge.cloud().connect(&world.cloud, kind, "fra1", "5", "provider-token")).unwrap();
    let made = block_on(edge.cloud().create_server(&world.cloud, kind, &test_release(), None)).unwrap().0;
    world.call_in(&made.id, 4096, true);
    let own = || block_on(world.cloud.create_address("provider-token", "fra1", "")).unwrap();
    own();
    world.cloud.lose_next_address();
    let said = block_on(edge.enable(&world.cloud, kind)).unwrap_err().to_string();
    assert!(said.contains("in ten minutes Weft tells your team which address may be it"), "{said}");
    own();
    world.clock.advance(TEN_MINUTES);
    let perhaps =
        "digitalocean may have made an address for an edge that did not come on: 95.217.0.51 or 95.217.0.52";
    assert_eq!(world.settle(&world.cloud), [perhaps]);
    assert_eq!(world.alerts(), [perhaps]);
    assert_eq!(world.billed().len(), 3, "none taken from its owner");
    assert!(world.asked().is_empty(), "said once");
}

/// The first ask's answer was lost and the second came on. Its address is on no server for a moment as the first is
/// settled, and the team was told to delete the address its apps answer at if it did not know it.
#[test]
fn the_edge_s_own_address_is_never_the_one_that_may_be_left_over() {
    let world = World::empty(FakeCloud::for_token("provider-token"));
    world.cloud.name_no_addresses();
    world.confirm_an_address();
    let (edge, kind) = (world.edge(), CloudKind::DigitalOcean);
    block_on(edge.cloud().connect(&world.cloud, kind, "fra1", "5", "provider-token")).unwrap();
    let made = block_on(edge.cloud().create_server(&world.cloud, kind, &test_release(), None)).unwrap().0;
    world.call_in(&made.id, 4096, true);
    world.cloud.lose_next_address();
    block_on(edge.enable(&world.cloud, kind)).unwrap_err();
    block_on(edge.enable(&world.cloud, kind)).unwrap();
    let own = block_on(weft_ports::EdgeStore::edge(&world.servers, &world.team)).unwrap().unwrap();
    // Its server is gone, and no other holds it yet.
    block_on(world.cloud.destroy("provider-token", made.machine.as_ref().unwrap())).unwrap();
    world.clock.advance(TEN_MINUTES);
    let said = world.settle(&world.cloud).join(" ");
    assert!(said.contains("95.217.0.50") && !said.contains(&own.address.to_string()), "{said}");
}

/// The control plane stopped, or the store's answer was lost, once the edge was recorded: the address is its own.
#[test]
fn an_address_its_edge_holds_is_never_given_back() {
    let world = World::new(&[8192, 4096]);
    let edge = world.enable().unwrap();
    let asked = EdgeAsked {
        team: world.team.clone(),
        cloud: CloudKind::Hetzner,
        label: "weft-edge-1".to_owned(),
        at: world.clock.now(),
        before: Vec::new(),
        made: Some((edge.address_id.clone(), edge.address)),
        told: false,
        giving: Giving::No,
    };
    block_on(world.servers.ask_address(&asked)).unwrap();
    world.clock.advance(TEN_MINUTES);
    assert!(world.settle(&world.cloud).is_empty());
    assert_eq!(world.billed(), [edge.address.to_string()], "every name of the team points at it");
    assert!(world.asked().is_empty());
}

/// The control plane stopped once the edge was recorded, and before it forgot that it had asked: a person who then left
/// the account for another had the live edge's address given back, with every name of the team pointing at it.
#[test]
fn leaving_the_account_gives_back_no_address_the_edge_holds() {
    let world = World::new(&[8192, 4096]);
    let edge = world.enable().unwrap();
    let asked = EdgeAsked {
        team: world.team.clone(),
        cloud: CloudKind::Hetzner,
        label: "weft-edge-1".to_owned(),
        at: world.clock.now(),
        before: Vec::new(),
        made: Some((edge.address_id.clone(), edge.address)),
        told: false,
        giving: Giving::No,
    };
    block_on(world.servers.ask_address(&asked)).unwrap();
    world.confirm_an_address();
    let again = AccountAsked {
        region: "fra1",
        max_servers: "5",
        token: "provider-token",
        size: None,
        leave_servers: true,
    };
    block_on(world.edge().connect(&world.cloud, CloudKind::Hetzner, &again)).unwrap();
    assert_eq!(world.billed(), [edge.address.to_string()], "every name of the team points at it");
    assert_eq!(world.routed_to(), edge.holder);
    assert!(world.asked().is_empty() && world.alerts().is_empty(), "it is the edge's, and nothing is left");
}

/// Providers number their addresses each on its own, so the id of one is no word on another's.
#[test]
fn an_address_is_not_an_edges_own_for_having_the_id_another_provider_gave_the_edges() {
    let world = World::new(&[8192, 4096]);
    let edge = world.enable().unwrap();
    let asked = EdgeAsked {
        team: world.team.clone(),
        cloud: CloudKind::Vultr,
        label: "weft-edge-1".to_owned(),
        at: world.clock.now(),
        before: Vec::new(),
        made: Some((edge.address_id.clone(), "192.0.2.7".parse().unwrap())),
        told: false,
        giving: Giving::No,
    };
    assert!(!asked.held_by(Some(&edge)), "it is billed by Vultr, and no edge has it");
    assert!(EdgeAsked { cloud: edge.cloud, ..asked }.held_by(Some(&edge)));
}

/// The model's `Pass` and what it must not run beside: an address looked at as its edge is recorded.
#[test]
fn edge_mode_is_turned_on_and_an_address_settled_under_the_teams_edge_lock() {
    let world = World::new(&[8192]);
    world.left_with(&timed_out());
    world.cloud.keep_addresses(None);
    world.clock.advance(TEN_MINUTES);
    let asked = world.asked().remove(0);
    let edge = world.edge();
    let held = block_on(world.servers.lock_edge(&world.team)).unwrap();
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut settling = Box::pin(edge.settle(&world.cloud, &asked));
    let mut enabling = Box::pin(edge.enable(&world.cloud, CloudKind::Hetzner));
    assert!(settling.as_mut().poll(&mut cx).is_pending() && enabling.as_mut().poll(&mut cx).is_pending());
    assert_eq!(world.billed(), ["95.217.0.50"], "nothing asked of the provider while another holds it");
    block_on(world.servers.unlock_edge(held));
    assert!(settling.as_mut().poll(&mut cx).is_ready());
    assert!(world.billed().is_empty());
}

/// An edge that is on, or an account that is not connected, says so to anybody who asks however long another holds it.
#[test]
fn what_keeps_edge_mode_from_being_turned_on_is_said_without_the_teams_edge_lock() {
    let world = World::new(&[8192]);
    let edge = world.edge();
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut told = |kind| Box::pin(edge.enable(&world.cloud, kind)).as_mut().poll(&mut cx);
    let held = block_on(world.servers.lock_edge(&world.team)).unwrap();
    let unconnected = told(CloudKind::Vultr);
    let missing = |error: &EdgeError| matches!(error, EdgeError::Clouds(CloudError::NotConnected("vultr")));
    assert!(matches!(&unconnected, Poll::Ready(Err(error)) if missing(error)), "{unconnected:?}");
    assert_eq!(told(CloudKind::Hetzner), Poll::Pending, "it is turned on under the lock alone");
    block_on(world.servers.unlock_edge(held));
    let on = world.enable().unwrap();
    let held = block_on(world.servers.lock_edge(&world.team)).unwrap();
    assert_eq!(told(CloudKind::Hetzner), Poll::Ready(Err(EdgeError::AlreadyOn(on.address))));
    block_on(world.servers.unlock_edge(held));
}

#[test]
fn disconnecting_the_account_gives_the_address_back_with_its_token() {
    let world = World::new(&[8192]);
    world.confirm_an_address();
    world.left_with(&timed_out());
    block_on(world.clouds.forget(&world.team, &world.id(0))).unwrap();
    world.cloud.keep_addresses(None);
    block_on(world.edge().disconnect(&world.cloud, CloudKind::Hetzner)).unwrap();
    assert!(world.billed().is_empty(), "with the token that was about to go");
    assert!(world.asked().is_empty() && world.alerts().is_empty());
}

/// Nobody is kept in an account whose token has run out; they are told what is left in it.
#[test]
fn disconnecting_an_account_that_keeps_the_address_says_where_it_is() {
    let world = World::new(&[8192]);
    world.confirm_an_address();
    world.left_with(&ProviderError::Refused("unauthorized".to_owned()));
    block_on(world.clouds.forget(&world.team, &world.id(0))).unwrap();
    block_on(world.edge().disconnect(&world.cloud, CloudKind::Hetzner)).unwrap();
    assert_eq!(world.alerts(), ["hetzner still holds 95.217.0.50, made for an edge that did not come on"]);
    let why = block_on(world.activity.recent_by(&world.team, EDGE, 1)).unwrap().remove(0).why;
    assert!(why.ends_with("if the address is there, delete it in hetzner's console"), "{why}");
    assert!(world.asked().is_empty());
}

/// To a token of another account the address is not there, which would read as given back.
#[test]
fn a_token_of_another_account_does_not_make_the_address_pass_for_gone() {
    let world = World::empty(FakeCloud::for_token("provider-token"));
    world.add("fra1", 8192);
    world.left_with(&timed_out());
    block_on(world.edge().cloud().destroy_server(&world.cloud, &world.made()[0])).unwrap();
    world.cloud.keep_addresses(None);
    let other = FakeCloud::for_token("other-token").numbered_after(100);
    let both = CloudAccounts(vec![&world.cloud, &other]);
    let another = AccountAsked {
        region: "fra1",
        max_servers: "5",
        token: "other-token",
        size: None,
        leave_servers: false,
    };
    let connect = |asked: &AccountAsked<'_>| {
        block_on(world.edge().connect(&both, CloudKind::Hetzner, asked)).map(|_| ())
    };
    let unseen = vec!["the edge address 95.217.0.50".to_owned()];
    assert_eq!(connect(&another), Err(CloudError::AnotherAccount { kind: "hetzner", unseen }));
    connect(&AccountAsked { leave_servers: true, ..another }).unwrap();
    assert!(world.billed().is_empty(), "given back with the token that sees it");
    assert!(world.asked().is_empty());
}

#[test]
fn an_address_given_back_is_told_by_the_next_look_when_its_entry_could_not_be_written() {
    let world = World::new(&[8192, 4096]);
    world.cloud.lose_next_address();
    world.enable().unwrap_err();
    world.clock.advance(TEN_MINUTES);
    world.activity.refuse_for(&world.team);
    let asked = world.asked().remove(0);
    let first = block_on(world.edge().settle(&world.cloud, &asked));
    assert!(first.is_err(), "{first:?}");
    assert!(world.billed().is_empty());
    assert_eq!(world.asked().len(), 1);
    world.activity.refuse_for(&TeamId::parse("another").unwrap());
    assert_eq!(world.settle(&world.cloud), ["gave 95.217.0.50 back to hetzner"]);
    assert!(world.settle(&world.cloud).is_empty() && world.asked().is_empty(), "said once");
}

#[path = "edge_asked_told_tests.rs"]
mod told;
