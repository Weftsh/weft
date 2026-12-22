use std::sync::Arc;

use weft_adapter_crypto::Ed25519Signer;
use weft_adapter_fakes::MemoryRuntime;

use super::*;
use crate::releases::tests::{Server, server};
use crate::tests::calling;

fn agent(server: &Server) -> Agent {
    calling(&server.data, Arc::new(MemoryRuntime::default()), "http://127.0.0.1:9")
        .with_releases(server.releases())
}

fn take(server: &Server) -> Update {
    Update::Take { version: "1.4.0".into(), releases: server.url() }
}

#[test]
fn a_release_it_could_not_fetch_is_not_one_it_could_not_run() {
    let server = server();
    let agent = agent(&server);
    // Nothing is published there: what a host that is down, or one that has not the release yet, comes to.
    assert!(!agent.move_agent(&take(&server)));
    assert_eq!(agent.releases.went_back(), None, "no word against the release");
    let said = agent.went_back().unwrap();
    assert_eq!((said.version.as_str(), said.unfetched, said.unanswered), ("1.4.0", true, false));
    assert!(said.why.contains("SHA256SUMS"), "{said:?}");
    // It is there the next time the server asks.
    server.publish("1.4.0");
    assert!(agent.move_agent(&take(&server)));
}

#[test]
fn a_release_that_is_not_wefts_is_said_to_be_one_it_does_not_run() {
    let server = server();
    let agent = agent(&server);
    let files = [("weft-agent", "agent"), ("weft-router", "router")];
    server.publish_signed("1.4.0", &files, &Ed25519Signer::ephemeral());
    assert!(!agent.move_agent(&take(&server)));
    let said = agent.went_back().unwrap();
    assert!(!said.unfetched && said.why.contains("not signed with Weft's release key"), "{said:?}");
}
