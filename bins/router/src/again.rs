//! A request sent again on a new connection when the app closed a kept-alive one as the request reached it. An app
//! server closes a connection it kept open once it has been idle a while (Node's after five seconds, Gunicorn's after
//! two), and a request the router sends on it at that moment meets the close: the app never read it, or read it and
//! answered nothing. The visitor was answered 502 for an app that was serving. A request whose method is idempotent may
//! be sent again after such a failure (RFC 9110, section 9.2.2), as browsers and Go's client do, and the router does it
//! only for one with no body, sent on a connection opened before the request: a request an app drops on a connection
//! opened for it is the app's own doing, and is never sent twice.

use std::error::Error as _;
use std::io;

use axum::body::{Body, HttpBody};
use axum::extract::Request;
use axum::http::{Extensions, HeaderMap, Method, Response, Uri, Version};
use hyper::body::Incoming;
use hyper_util::client::legacy::Error;
use tokio::time::Instant;

use crate::proxy::AppClient;

/// How many times one request is sent at most: each kept connection the app closed is dropped from the pool, so a
/// request finds a live one, or a new one, within a few.
const TRIES: usize = 4;

/// When a connection to an app was opened, carried by each connection the router opens ([`crate::opening`]).
#[derive(Clone, Copy)]
pub(crate) struct OpenedAt(pub(crate) Instant);

/// Sends `request` to an app through `client`, and again as the module says when a kept connection was closed under it.
pub(crate) async fn send(client: &AppClient, request: Request) -> Result<Response<Incoming>, Error> {
    let Some(again) = Again::of(&request) else { return client.request(request).await };
    let (mut request, mut tries) = (request, 1);
    loop {
        let started = Instant::now();
        match client.request(request).await {
            Err(error) if tries < TRIES && closed_kept(&error, started) => {
                tries += 1;
                request = again.request();
            }
            answered => return answered,
        }
    }
}

/// What a request that may be sent again is made of: an idempotent method, and no body.
struct Again {
    method: Method,
    uri: Uri,
    version: Version,
    headers: HeaderMap,
}

impl Again {
    fn of(request: &Request) -> Option<Self> {
        let idempotent =
            [Method::GET, Method::HEAD, Method::OPTIONS, Method::TRACE, Method::PUT, Method::DELETE];
        (idempotent.contains(request.method()) && request.body().is_end_stream()).then(|| Self {
            method: request.method().clone(),
            uri: request.uri().clone(),
            version: request.version(),
            headers: request.headers().clone(),
        })
    }

    fn request(&self) -> Request {
        let mut request = Request::new(Body::empty());
        *request.method_mut() = self.method.clone();
        *request.uri_mut() = self.uri.clone();
        *request.version_mut() = self.version;
        *request.headers_mut() = self.headers.clone();
        request
    }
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
