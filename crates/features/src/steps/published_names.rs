//! `https.feature`: a name Weft has published itself, on a server whose own resolver does not know it yet (decision
//! 0210).

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;

use cucumber::{given, when};

use super::comes_to::comes_to;
use super::https::ANSWERED_WITHIN;
use crate::world::Weft;

/// A server's own resolver that finds no name there is, as one that asked before the name was made and remembers.
pub(super) struct FindsNoName;

impl weft_router::tls::HostDns for FindsNoName {
    fn lookup<'a>(&'a self, _: &'a str) -> Pin<Box<dyn Future<Output = Vec<IpAddr>> + Send + 'a>> {
        Box::pin(async { Vec::new() })
    }
}

/// In place of the one the background started, whose names under `.test` no public authority issues for.
#[given(expr = "a control plane that names apps under {string} is running")]
async fn names_apps_under(world: &mut Weft, platform: String) {
    world.platform = Some(platform);
    super::projects::start_control_plane(world, false, false).await;
}

#[given(expr = "a server at {word} is connected, whose own resolver finds no app's name")]
async fn a_server_whose_resolver_finds_nothing(world: &mut Weft, address: String) {
    let authority = Arc::new(weft_adapter_fakes::TestCa::new().unwrap());
    world.server_address = Some(address.parse().unwrap());
    world.finds_no_name = true;
    world.authority = Some(Arc::clone(&authority));
    super::builds::connect_a_server(world, Some(authority)).await;
}

/// The names loop publishes on its own and tells the servers, so the server calls in until its table says so.
#[when(expr = "the server hears that Weft has published {string}")]
async fn hears_of_the_name(world: &mut Weft, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let routes = world.agent_data.as_ref().expect("no server is connected").path().join("routes.json");
    let agent = world.agent.as_ref().expect("no server is connected");
    let published = vec![world.server_address.unwrap()];
    let hears = async || {
        let agent = Arc::clone(agent);
        tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
        let table: weft_contracts::RoutingTable =
            serde_json::from_slice(&std::fs::read(&routes).unwrap()).unwrap();
        let heard = table.routes.into_iter().find(|route| route.host == host).map(|route| route.published);
        // Only nothing yet is waited out: an address that is not the server's is wrong, whatever it hears later.
        if let Some(at) = heard.as_ref().filter(|at| !at.is_empty()) {
            assert_eq!(*at, published, "{host}");
        }
        heard
    };
    let place = format!("where the server hears {host} is published");
    comes_to(ANSWERED_WITHIN, &place, hears, |heard| heard.as_ref() == Some(&published)).await;
}
