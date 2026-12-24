//! `wildcard-previews.feature`: the previews wildcard, proved by a DNS-01 value the router hands its agent, the agent
//! hands the control plane, and the control plane's name server answers (decision 0101).

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use weft_contracts::{AgentAnswer, AgentCommand};

use super::builds::connect_a_server;
use crate::world::Weft;

/// Where the control plane's name server answers.
fn name_server(world: &Weft) -> std::net::SocketAddr {
    world.dns.as_ref().expect("the control plane answers no DNS").address()
}

/// A server whose router serves HTTPS with certificates from a test authority that checks DNS-01 values in the
/// control plane's own name server, as Let's Encrypt asks DNS, and asks for names under `.test` as a router
/// trusting a test authority does.
#[given("a server that proves the previews wildcard is connected")]
async fn a_server_that_proves_the_wildcard(world: &mut Weft) {
    let at = name_server(world);
    let lookup = move |name: String| async move {
        weft_adapter_nameserver::ask_txt(at, &name).await.unwrap_or_default()
    };
    let authority = Arc::new(weft_adapter_fakes::TestCa::new().unwrap().resolving(lookup));
    world.authority = Some(Arc::clone(&authority));
    world.any_name = true;
    connect_a_server(world, Some(authority)).await;
}

#[given(expr = "the authority issues no more wildcards this week")]
fn no_more_wildcards(world: &mut Weft) {
    world.authority.as_ref().expect("no test authority").refuse_wildcards();
}

#[then(expr = "the authority found the router's value at {string}")]
fn found_the_value(world: &mut Weft, name: String) {
    let found = world.authority.as_ref().expect("no test authority").found();
    assert!(found.iter().any(|(at, _)| *at == name), "found {found:?}");
}

/// What the control plane's name server holds at `name`, once it holds nothing or two seconds have passed: values
/// are published and taken down by the names loop, not by the request that asked.
#[then(expr = "nothing is published at {string} any more")]
#[then(expr = "nothing is published at {string}")]
async fn nothing_is_published(world: &mut Weft, name: String) {
    let at = name_server(world);
    let mut values = weft_adapter_nameserver::ask_txt(at, &name).await.unwrap();
    // ast-grep-ignore: test-wait-counted-in-looks -- limited by looks, not by a time: #924.
    for _ in 0..100 {
        if values.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        values = weft_adapter_nameserver::ask_txt(at, &name).await.unwrap();
    }
    assert!(values.is_empty(), "{name} holds {values:?}");
}

/// Asks the server's agent over its socket, as the router beside it does.
#[when(expr = "the server's agent is asked to publish a value at {string}")]
async fn the_agent_is_asked_to_publish(world: &mut Weft, name: String) {
    let socket =
        world.agent_data.as_ref().expect("no server is connected").path().join(weft_contracts::AGENT_SOCKET);
    let mut stream = tokio::net::UnixStream::connect(socket).await.unwrap();
    // A value shaped as ACME's: 32 bytes in base64url.
    let command = AgentCommand::Publish { name, value: "A".repeat(43) };
    let mut line = serde_json::to_string(&command).unwrap();
    line.push('\n');
    stream.write_all(line.as_bytes()).await.unwrap();
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).await.unwrap();
    world.agent_answer = Some(serde_json::from_str(&answer).unwrap());
}

#[then(expr = "the control plane refuses, saying {string}")]
fn the_control_plane_refuses(world: &mut Weft, text: String) {
    match world.agent_answer.take().expect("the agent was asked nothing") {
        AgentAnswer::Failed { reason } => assert!(reason.contains(&text), "{reason}"),
        other => panic!("the agent answered {other:?}"),
    }
}

/// The handshake is made with the certificate the router holds for the name; a preview asks who is opening it.
#[then(expr = "{string} answers over HTTPS, asking who is opening it")]
async fn answers_over_https_asking_for_sign_in(world: &mut Weft, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let answer = super::https::https_get(world, &host).await;
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
}
