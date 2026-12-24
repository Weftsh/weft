//! Steps for the control plane answering DNS for Weft's domains (decision 0050).

use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use cucumber::{given, then};
use weft_adapter_nameserver::{Answered, Authority, NameServer, ask};
use weft_control_plane::loops::Loops;

use super::builds::a_server_is_connected;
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

/// What `question` is answered, asked again while nobody answers it, as a resolver does: a datagram that was lost, or a
/// name server that a busy machine did not run for the 2 seconds one question waits, says nothing about the name.
pub(super) async fn asked_until_answered<T, F>(question: impl Fn() -> F) -> io::Result<T>
where
    F: Future<Output = io::Result<T>>,
{
    let deadline = Instant::now() + ANSWERED_WITHIN;
    loop {
        match question().await {
            Err(error) if error.kind() == io::ErrorKind::TimedOut && Instant::now() < deadline => {}
            answered => return answered,
        }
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

/// What the control plane's name server says of `name`, once it says `expected` or two seconds have passed:
/// names are published by a loop that hears of each change, not by the request that made it.
async fn answer(world: &Weft, name: &str, expected: &Answered) -> Answered {
    let name = super::hosts::scoped_host(world, name).await;
    let at = world.dns.as_ref().expect("the control plane answers no DNS").address;
    let mut answered = ask(at, &name).await.unwrap();
    // ast-grep-ignore: test-wait-counted-in-looks -- limited by looks, not by a time: #924.
    for _ in 0..100 {
        if &answered == expected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        answered = ask(at, &name).await.unwrap();
    }
    answered
}

#[given(expr = "{string} resolves to {word}")]
#[then(expr = "{string} resolves to {word}")]
async fn resolves_to(world: &mut Weft, name: String, address: String) {
    let expected = Answered::Addresses(vec![address.parse::<IpAddr>().unwrap()]);
    assert_eq!(answer(world, &name, &expected).await, expected, "{name}");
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
    assert_eq!(answer(world, &name, &Answered::Refused).await, Answered::Refused, "{name}");
}
