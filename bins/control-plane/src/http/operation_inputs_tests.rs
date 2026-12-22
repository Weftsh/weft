//! Every operation's handler reads exactly the inputs the contract lists for it (decision 0030): the check on a
//! token's scope, the CLI's words, MCP's tools and the OpenAPI document are made from that list, so a field a handler
//! read beside it would be judged by none of them, and one it passed over would be a promise not kept.

use std::collections::BTreeSet;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::{Extension, Router};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_contracts::{OPERATIONS, Operation};
use weft_domain::{Caller, TeamId};

use super::tests::{method, path, state};
use super::{Team, operations};
use crate::state::InMemory;

const UNKNOWN: &str = "weft_unknown";

/// What `op`'s own handler answers a request that says one field it cannot know.
async fn told_an_unknown_field(handlers: &Router, op: &Operation) -> (StatusCode, String) {
    let (query, body) = if op.uses_query() {
        (format!("?{UNKNOWN}=true"), Body::empty())
    } else {
        (String::new(), Body::from(format!(r#"{{"{UNKNOWN}":true}}"#)))
    };
    let request = Request::builder()
        .method(method(op))
        .uri(format!("{}{query}", path(op)))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap();
    let response = handlers.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    (status, text)
}

/// The fields serde says a type has: "unknown field `x`, expected one of `a`, `b`".
fn expected(answer: &str) -> BTreeSet<&str> {
    let (_, expected) = answer.split_once(", expected").unwrap_or_default();
    expected.split('`').skip(1).step_by(2).collect()
}

#[tokio::test]
async fn every_handler_reads_the_inputs_the_contract_lists_and_refuses_any_other() {
    // With none of the layers that stand before them.
    let handlers = operations::<InMemory>()
        .layer(Extension(Team(TeamId::first())))
        .layer(Extension(Caller::Operator))
        .with_state(state());
    let mut wrong = Vec::new();
    for op in OPERATIONS {
        let listed: BTreeSet<_> =
            op.inputs.iter().map(|input| input.name).filter(|name| !op.in_path(name)).collect();
        if listed.is_empty() {
            // Its handler reads no body and no query: `crate::inputs` refuses both.
            continue;
        }
        let (status, answer) = told_an_unknown_field(&handlers, op).await;
        let refused = status.is_client_error() && answer.contains(&format!("unknown field `{UNKNOWN}`"));
        if !refused {
            wrong.push(format!("{} takes a field it does not know: {status} {answer}", op.id));
        } else if expected(&answer) != listed {
            wrong.push(format!("{} reads {:?}, and the contract lists {listed:?}", op.id, expected(&answer)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
