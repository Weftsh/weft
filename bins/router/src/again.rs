//! A request sent again on a new connection when the app closed a kept-alive one as the request reached it. An app
//! server closes a connection it kept open once it has been idle a while (Node's after five seconds, Gunicorn's after
//! two), and a request the router sends on it at that moment meets the close: the app never read it, or read it and
//! answered nothing. The visitor was answered 502 for an app that was serving. A request whose method is idempotent may
//! be sent again after such a failure (RFC 9110, section 9.2.2), as browsers and Go's client do, and the router does it
//! only for one with no body, sent on a connection opened before the request: a request an app drops on a connection
//! opened for it is the app's own doing, and is never sent twice. So is this server's own delivery of a background job,
//! with its payload: deliveries are at least once (decision 0057), and one cut off by such a close was a failed attempt
//! of a job the app never saw. A visitor's POST is never sent twice, whatever headers it carries.

use std::error::Error as _;
use std::io;

use axum::body::{Body, Bytes, HttpBody};
use axum::extract::Request;
use axum::http::{Extensions, HeaderMap, Method, Response, Uri, Version};
use hyper::body::Incoming;
use hyper_util::client::legacy::Error;
use tokio::time::Instant;
use weft_domain::background_job::MAX_PAYLOAD_BYTES;

use crate::firewall::ThisServer;
use crate::proxy::AppClient;

/// How many times one request is sent at most: each kept connection the app closed is dropped from the pool, so a
/// request finds a live one, or a new one, within a few.
const TRIES: usize = 4;

/// When a connection to an app was opened, carried by each connection the router opens ([`crate::opening`]).
#[derive(Clone, Copy)]
pub(crate) struct OpenedAt(pub(crate) Instant);

/// The header naming the background job a delivery is for, which the agent sends with each (decision 0057).
const JOB_ID: &str = "x-weft-job-id";

/// Why a request reached no answer from its app.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unsent {
    /// The connection to the app failed.
    #[error(transparent)]
    App(#[from] Error),
    /// A job's payload, kept to send it again, could not be read from the agent that sent it.
    #[error("the job's payload could not be read: {0}")]
    Payload(axum::Error),
}

/// Sends `request` to an app through `client`, and again as the module says when a kept connection was closed under it.
pub(crate) async fn send(client: &AppClient, request: Request) -> Result<Response<Incoming>, Unsent> {
    let (mut request, again) = Again::of(request).await?;
    let Some(again) = again else { return Ok(client.request(request).await?) };
    let mut tries = 1;
    loop {
        let started = Instant::now();
        match client.request(request).await {
            Err(error) if tries < TRIES && closed_kept(&error, started) => {
                tries += 1;
                request = again.request();
            }
            answered => return Ok(answered?),
        }
    }
}

/// What a request that may be sent again is made of: an idempotent method and no body, or this server's own delivery
/// of a job and its payload.
struct Again {
    method: Method,
    uri: Uri,
    version: Version,
    headers: HeaderMap,
    body: Bytes,
}

impl Again {
    /// `request` as it is to be sent, and what to send again when it may be: a delivery's payload is read in full first,
    /// as the router keeps it.
    async fn of(request: Request) -> Result<(Request, Option<Self>), Unsent> {
        let idempotent =
            [Method::GET, Method::HEAD, Method::OPTIONS, Method::TRACE, Method::PUT, Method::DELETE];
        if idempotent.contains(request.method()) && request.body().is_end_stream() {
            let again = Self::keeping(&request, Bytes::new());
            return Ok((request, Some(again)));
        }
        if !delivery(&request) {
            return Ok((request, None));
        }
        let (parts, body) = request.into_parts();
        let payload = axum::body::to_bytes(body, MAX_PAYLOAD_BYTES).await.map_err(Unsent::Payload)?;
        let request = Request::from_parts(parts, Body::from(payload.clone()));
        let again = Self::keeping(&request, payload);
        Ok((request, Some(again)))
    }

    fn keeping(request: &Request, body: Bytes) -> Self {
        Self {
            method: request.method().clone(),
            uri: request.uri().clone(),
            version: request.version(),
            headers: request.headers().clone(),
            body,
        }
    }

    fn request(&self) -> Request {
        let body = if self.body.is_empty() { Body::empty() } else { Body::from(self.body.clone()) };
        let mut request = Request::new(body);
        *request.method_mut() = self.method.clone();
        *request.uri_mut() = self.uri.clone();
        *request.version_mut() = self.version;
        *request.headers_mut() = self.headers.clone();
        request
    }
}

/// Whether `request` is this server's own delivery of a background job (the firewall found its key), its payload no
/// more than a job's may be.
fn delivery(request: &Request) -> bool {
    request.extensions().get::<ThisServer>().is_some()
        && request.method() == Method::POST
        && request.headers().contains_key(JOB_ID)
        && request.body().size_hint().upper().is_some_and(|most| most <= MAX_PAYLOAD_BYTES as u64)
}

/// Whether `error` is a connection opened before `started` that the app closed before answering.
fn closed_kept(error: &Error, started: Instant) -> bool {
    let kept = error.connect_info().is_some_and(|connected| {
        let mut extensions = Extensions::new();
        connected.get_extras(&mut extensions);
        extensions.get::<OpenedAt>().is_some_and(|opened| opened.0 < started)
    });
    kept && closed(error)
}

/// Whether the connection ended under the request: closed, reset or broken before any answer came back.
fn closed(error: &Error) -> bool {
    let mut cause = error.source();
    while let Some(now) = cause {
        if let Some(hyper) = now.downcast_ref::<hyper::Error>()
            && (hyper.is_incomplete_message() || hyper.is_canceled())
        {
            return true;
        }
        if let Some(io) = now.downcast_ref::<io::Error>() {
            use io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset};
            if matches!(io.kind(), ConnectionReset | BrokenPipe | ConnectionAborted) {
                return true;
            }
        }
        cause = now.source();
    }
    false
}

#[cfg(test)]
#[path = "again_tests.rs"]
mod tests;
