//! Steps for the control plane answering DNS for Weft's domains (decision 0050).

use std::net::IpAddr;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_fakes::MemoryDns;
use weft_adapter_nameserver::{Answered, Authority, NameServer, ask};
use weft_control_plane::loops::Loops;

use super::builds::a_server_is_connected;
use super::comes_to::comes_to;
use super::https::ANSWERED_WITHIN;
use crate::world::Weft;

/// The control plane's name server and its names loop, both stopped with the scenario.
#[derive(Debug)]
pub(crate) struct Answering {
    server: NameServer,
    address: std::net::SocketAddr,
    _loops: Loops,
}

impl Answering {
    /// Where the name server answers.
    pub(crate) fn address(&self) -> std::net::SocketAddr {
        self.address
    }
}

#[given("the control plane answers DNS for its domains")]
async fn the_control_plane_answers_dns(world: &mut Weft) {
    answers_dns(world, false).await;
}

/// As where the domains are only resolved inside one network, whose servers have private addresses
/// (`WEFT_DNS_PRIVATE_ADDRESSES`): the scenario's real servers, each at an address of its own on the loopback.
#[given("the control plane answers DNS for its domains inside one network")]
async fn answers_dns_inside_one_network(world: &mut Weft) {
    answers_dns(world, true).await;
}

async fn answers_dns(world: &mut Weft, private: bool) {
    let state = *world.control_plane.clone().expect("the control plane is not running");
    let authority =
        Authority::new(&[&state.domains.platform, &state.domains.previews], &["ns1.example.net"]).unwrap();
    let server = NameServer::new(authority);
    let serving = server.serve(([127, 0, 0, 1], 0).into()).await.unwrap();
    let address = serving.address;
    let mut loops = weft_control_plane::names_publish::answering(serving);
    loops.start("names", weft_control_plane::names::run(state, server.clone(), private, Duration::ZERO));
    world.dns = Some(Answering { server, address, _loops: loops });
}

#[given(expr = "a server at {word} is connected")]
async fn a_server_at_is_connected(world: &mut Weft, address: String) {
    world.server_address = Some(address.parse().unwrap());
    a_server_is_connected(world).await;
}

/// Waits until the control plane's name server says `expected` of `name`: names are published by a loop that hears of
/// each change, not by the request that made it.
async fn comes_to_say(world: &Weft, name: &str, expected: &Answered) {
    let name = super::hosts::scoped_host(world, name).await;
    let at = world.dns.as_ref().expect("the control plane answers no DNS").address;
    let said = async || ask(at, &name).await.unwrap();
    let place = format!("Weft's DNS, which should say {expected:?} of {name},");
    comes_to(ANSWERED_WITHIN, &place, said, |said| said == expected).await;
}

#[given(expr = "{string} resolves to {word}")]
#[then(expr = "{string} resolves to {word}")]
async fn resolves_to(world: &mut Weft, name: String, address: String) {
    let expected = Answered::Addresses(vec![address.parse::<IpAddr>().unwrap()]);
    comes_to_say(world, &name, &expected).await;
}

/// A name that is not there could merely not be there yet: one pass of the names loop is run first, so what
/// is answered is what the zone holds with everything up to date.
#[given(expr = "{string} does not exist")]
#[then(expr = "{string} does not exist")]
async fn does_not_exist(world: &mut Weft, name: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let dns = world.dns.as_ref().expect("the control plane answers no DNS");
    weft_control_plane::names::publish_once(state, &dns.server, false).await.unwrap();
    let name = super::hosts::scoped_host(world, &name).await;
    assert_eq!(ask(dns.address, &name).await.unwrap(), Answered::NoSuchName, "{name}");
}

#[then(expr = "a question about {string} is refused")]
async fn is_refused(world: &mut Weft, name: String) {
    comes_to_say(world, &name, &Answered::Refused).await;
}

/// In place of the control plane's own name server, whose loop never has a name refused. That the control plane publishes
/// names at all it goes on knowing from that loop.
#[given("a DNS provider publishes Weft's names in place of the control plane")]
fn a_provider_publishes(world: &mut Weft) {
    assert!(world.dns.take().is_some(), "no names loop ran");
    world.dns_provider = Some(Box::default());
}

fn provider(world: &Weft) -> &MemoryDns {
    world.dns_provider.as_deref().expect("no DNS provider publishes Weft's names")
}

/// One pass of Weft's names, as its loop makes one every half minute.
#[given("Weft publishes its names at the DNS provider")]
#[when("Weft publishes its names at the DNS provider")]
async fn publishes_at_the_provider(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    weft_control_plane::names::publish_once(state, provider(world), false).await.unwrap();
}

#[when(expr = "the DNS provider refuses every change of {word}")]
async fn the_provider_refuses(world: &mut Weft, name: String) {
    let name = super::hosts::scoped_host(world, &name).await;
    assert!(!provider(world).addresses(&name).is_empty(), "{name} is not published");
    provider(world).refuse(&name);
}

#[when(expr = "the DNS provider takes changes of {word} again")]
async fn the_provider_accepts(world: &mut Weft, name: String) {
    let name = super::hosts::scoped_host(world, &name).await;
    provider(world).accept(&name);
}

#[then("`weft activity` says nothing of an address that is not given back")]
async fn activity_says_nothing_of_it(world: &mut Weft) {
    let outcome = super::projects::weft(world, "weft activity", crate::world::TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(!outcome.stdout.contains("not given back"), "{}", outcome.stdout);
}
