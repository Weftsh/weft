//! Steps for the control plane answering DNS for Weft's domains (decision 0050).

use std::net::IpAddr;
use std::time::Duration;

use cucumber::{given, then};
use weft_adapter_nameserver::{Answered, Authority, NameServer, Serving, ask};

use super::builds::a_server_is_connected;
use crate::world::Weft;

/// The control plane's name server and its names loop, both stopped with the scenario.
#[derive(Debug)]
pub(crate) struct Answering {
    server: NameServer,
    serving: Serving,
    publishing: tokio::task::JoinHandle<()>,
}

impl Answering {
    /// Where the name server answers.
    pub(crate) fn address(&self) -> std::net::SocketAddr {
        self.serving.address
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        self.publishing.abort();
    }
}

#[given("the control plane answers DNS for its domains")]
async fn the_control_plane_answers_dns(world: &mut Weft) {
    let state = *world.control_plane.clone().expect("the control plane is not running");
    let authority =
        Authority::new(&[&state.domains.platform, &state.domains.previews], &["ns1.example.net"]).unwrap();
    let server = NameServer::new(authority);
    let serving = server.serve(([127, 0, 0, 1], 0).into()).await.unwrap();
    let publishing =
        tokio::spawn(weft_control_plane::names::run(state, server.clone(), false, std::time::Duration::ZERO));
    world.dns = Some(Answering { server, serving, publishing });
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
    let at = world.dns.as_ref().expect("the control plane answers no DNS").serving.address;
    let mut answered = ask(at, &name).await.unwrap();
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
    assert_eq!(ask(dns.serving.address, &name).await.unwrap(), Answered::NoSuchName, "{name}");
}

#[then(expr = "a question about {string} is refused")]
async fn is_refused(world: &mut Weft, name: String) {
    assert_eq!(answer(world, &name, &Answered::Refused).await, Answered::Refused, "{name}");
}
