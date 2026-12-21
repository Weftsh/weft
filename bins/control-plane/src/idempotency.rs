//! Writes sent with an `Idempotency-Key` happen once (decision 0031, `specs/tla/Idempotency.tla`). A layer in
//! front of every API write: the first request with a key runs and its answer is kept; the same request again
//! gets that answer back, marked as replayed, without running or being counted again; a request while the
//! first is in flight, or another request under the same key, is refused. Keys are the caller's own.

use axum::body::{Body, to_bytes};
use axum::extract::{MatchedPath, Request, State};
use axum::http::request::Parts;
use axum::http::uri::PathAndQuery;
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use weft_application::Begun;
use weft_contracts::{ErrorCode, IDEMPOTENCY_KEY_HEADER, REPLAYED_HEADER};
use weft_domain::{Caller, IdempotencyScope};

use crate::http::{Failure, Team};
use crate::state::{AppState, Stores};

/// The most of a request or an answer kept: far more than any the API sends.
const LONGEST: usize = 4 << 20;

pub(crate) async fn once_per_key<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let key = request.headers().get(IDEMPOTENCY_KEY_HEADER).map(|v| v.to_str().map(str::to_owned));
    // A folder's archive (decision 0096) is taken once whatever is sent again, and is far too large to keep.
    let archive = request.extensions().get::<MatchedPath>().map(MatchedPath::as_str)
        == Some(weft_contracts::uploads::SEND_ROUTE.1);
    let Some(key) = key.filter(|_| request.method() != Method::GET && !archive) else {
        return next.run(request).await;
    };
    let Ok(key) = key else {
        return Failure::new(ErrorCode::InvalidInput, "the idempotency key is not visible ASCII")
            .into_response();
    };
    // Both are there: the layer outside this one lets nobody by without them.
    let (Some(Team(team)), Some(caller)) = (request.extensions().get(), request.extensions().get::<Caller>())
    else {
        return Failure::new(ErrorCode::Unauthorized, "an idempotency key is its caller's").into_response();
    };
    let scope = IdempotencyScope::of(team, caller);
    let (parts, body) = request.into_parts();
    let Ok(body) = to_bytes(body, LONGEST).await else {
        return Failure::new(ErrorCode::InvalidInput, "the request is too large").into_response();
    };
    let keys = state.idempotency();
    match keys.begin(&scope, &key, &asked(&parts, &body)).await {
        Err(error) => Failure::new(ErrorCode::InvalidInput, error.to_string()).into_response(),
        Ok(Begun::Busy) => Failure::new(
            ErrorCode::Conflict,
            format!(
                "a request with idempotency key `{key}` is in flight, or was cut off: see what it did, then send \
                 it again with a new key"
            ),
        )
        .into_response(),
        Ok(Begun::Mismatch) => Failure::new(
            ErrorCode::InvalidInput,
            format!("idempotency key `{key}` was used for another request: use a new key for a new request"),
        )
        .into_response(),
        Ok(Begun::Replay { status, body }) => replayed(status, body),
        Ok(Begun::Run) => {
            let response = next.run(Request::from_parts(parts, Body::from(body))).await;
            let (parts, body) = response.into_parts();
            // The write has happened by now, so the key is kept whatever the answer: giving it back would let
            // a retry write again.
            let (body, kept) = match to_bytes(body, LONGEST).await {
                Ok(body) => (body.clone(), String::from_utf8_lossy(&body).into_owned()),
                Err(_) => {
                    let note = r#"{"code":"internal","message":"the answer was too large to keep"}"#;
                    (note.into(), note.to_owned())
                }
            };
            if let Err(error) = keys.finish(&scope, &key, parts.status.as_u16(), &kept).await {
                // The write happened; only its record is missing. Say so on the side and answer as usual.
                eprintln!("idempotency: the answer under `{key}` was not kept: {error}");
            }
            Response::from_parts(parts, Body::from(body))
        }
    }
}

/// The request as it was asked, whole: its method, its path with what its query says (where a `DELETE` says all it
/// takes, a dry run included), and its body as it came.
fn asked(parts: &Parts, body: &[u8]) -> Vec<u8> {
    let target = parts.uri.path_and_query().map_or_else(|| parts.uri.path(), PathAndQuery::as_str);
    [format!("{} {target}\n", parts.method).as_bytes(), body].concat()
}

fn replayed(status: u16, body: String) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    let mut response = (status, body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(REPLAYED_HEADER, HeaderValue::from_static("true"));
    response
}

#[cfg(test)]
#[path = "idempotency_tests.rs"]
mod tests;
