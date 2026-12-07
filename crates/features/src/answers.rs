//! Every answer the control plane gives a scenario is held to the OpenAPI document (decision 0110): a layer in front
//! of the control plane the scenarios run reads each answer to an operation of the contract, checks it against the
//! document's schema for its status, and keeps what does not fit for the run to fail on, with the operation and why.

use std::sync::{LazyLock, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use serde_json::Value;

static DOCUMENT: LazyLock<Value> = LazyLock::new(weft_contracts::openapi::document);
static UNFIT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The layer: `router.layer(axum::middleware::from_fn(answers::held))`.
pub(crate) async fn held(request: Request, next: Next) -> Response {
    let (method, path) = (request.method().clone(), request.uri().to_string());
    let response = next.run(request).await;
    let Some(op) = weft_contracts::operations::operation_for(method.as_str(), &path) else { return response };
    let (parts, body) = response.into_parts();
    let bytes = to_bytes(body, usize::MAX).await.unwrap_or_default();
    let answer: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let status = parts.status.as_u16();
    if let Err(why) = weft_contracts::openapi::answer_fits(&DOCUMENT, op.id, status, &answer) {
        UNFIT.lock().unwrap().push(format!("{method} {path} ({}) answered {status}: {why}", op.id));
    }
    Response::from_parts(parts, Body::from(bytes))
}

/// What the run's answers did not fit, each with its operation and why.
pub(crate) fn unfit() -> Vec<String> {
    UNFIT.lock().unwrap().clone()
}
