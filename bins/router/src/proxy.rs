//! Forwarding a request to the app that serves it, on this server, or to the router it moved to, and its answer
//! back; and a connection the visitor and the app agree to switch to another protocol (a WebSocket), joined end to
//! end for as long as both keep it open.

use std::net::IpAddr;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{StatusCode, Uri, Version};
use axum::response::{IntoResponse, Response};
use http_body_util::BodyExt;
use hyper::upgrade::OnUpgrade;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo};

use crate::opening::Paced;
use crate::preview::let_in::LetIn;

/// One connection pool for every app on the server.
pub(crate) type AppClient = Client<Paced, Body>;

/// Each write to an app leaves at once (`TCP_NODELAY`), as on every connection the router takes: a request's body
/// sent after its head would otherwise wait for the app's acknowledgement of the head. New connections to an app are
/// opened no faster than it takes them ([`Paced`]).
pub(crate) fn client() -> AppClient {
    let mut connector = HttpConnector::new();
    connector.set_nodelay(true);
    Client::builder(TokioExecutor::new()).build(Paced::new(connector))
}

/// Headers that describe one connection, not the request: never passed on (RFC 9110, section 7.6.1).
const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// Where a request goes on to.
pub(crate) enum Via<'a> {
    /// The app on this server at `127.0.0.1:<port>`.
    App(&'a AppClient, &'a str),
    /// Another of the team's routers, the one the app moved to (decision 0071), connected. It is sent the
    /// request whole, sign-in cookies and all: who may open the app is for that router to decide.
    Router(crate::forward::Sender),
    /// The router of another of the team's servers, over the channel between them, for a call to an app it runs
    /// (decision 0167), connected.
    Crossing(crate::forward::Sender),
}

/// What `forward` holds while an answer is on its way, told when the answer has started to come back.
pub(crate) trait Held: Send + 'static {
    /// The answer's head has come back.
    fn answered(&self) {}
}

impl Held for () {}

/// A replica's request, and whatever else keeps its app awake: the replica is timed (decision 0170).
impl<Awake: Send + 'static> Held for (Option<Awake>, crate::load::InFlight) {
    fn answered(&self) {
        self.1.answered();
    }
}

/// Sends `request` on `via` for `path_and_query`, keeping the visitor's `Host` and saying who asked, and whether
/// over HTTPS, in the `X-Forwarded-*` headers. `held` is kept until the answer has gone back, or, for a WebSocket,
/// until the socket closes: the replica counts as busy and the app is not frozen while it is in use.
pub(crate) async fn forward<H: Held>(
    via: Via<'_>,
    path_and_query: &str,
    (host, secure): (&str, bool),
    visitor: Option<IpAddr>,
    request: Request,
    held: H,
) -> Response {
    let to_app = matches!(via, Via::App(..));
    let (whom, said) = match &via {
        Via::App(..) => ("its app", "This app is not answering. It may be restarting: try again."),
        Via::Router(_) => (
            "the router it moved to",
            "The server this app moved to is not answering: try again in a moment.",
        ),
        Via::Crossing(_) => (
            "the router of the server it runs on",
            "The server this app runs on did not take the call: try again.",
        ),
    };
    let uri = match &via {
        Via::App(_, upstream) => format!("http://{upstream}{path_and_query}").parse::<Uri>(),
        Via::Router(_) | Via::Crossing(_) => path_and_query.parse::<Uri>(),
    };
    let (Ok(uri), Ok(host_header)) = (uri, HeaderValue::from_str(host)) else {
        return plain(StatusCode::BAD_REQUEST, "That path cannot be passed on.");
    };
    let (mut parts, body) = request.into_parts();
    // A switch of protocol is the one hop-by-hop thing passed on: both ends must agree to it.
    let switch = switch_asked(&parts.headers);
    let visitor_side = switch.as_ref().and_then(|_| parts.extensions.remove::<OnUpgrade>());
    // Apps are spoken to in HTTP/1.1, and visitors answered in their own version, whatever the app replies in.
    let visitor_version = parts.version;
    parts.version = Version::HTTP_11;
    parts.uri = uri;
    strip_hop_by_hop(&mut parts.headers);
    if to_app {
        crate::preview::strip_credentials(&mut parts.headers);
    }
    // A visitor on HTTP/2 names the host in the request line alone; HTTP/1.1 needs it in a header.
    parts.headers.entry(header::HOST).or_insert(host_header);
    if let Some(protocol) = &switch {
        parts.headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        parts.headers.insert(header::UPGRADE, protocol.clone());
    }
    let forwarded = [
        ("x-forwarded-host", Some(host.to_owned())),
        ("x-forwarded-proto", Some(if secure { "https" } else { "http" }.to_owned())),
        // Only the address the router decided on: whatever the visitor wrote here is replaced (decision 0056).
        ("x-forwarded-for", visitor.map(|address| address.to_string())),
    ];
    for (name, value) in forwarded {
        if let Some(value) = value.and_then(|v| HeaderValue::from_str(&v).ok()) {
            parts.headers.insert(HeaderName::from_static(name), value);
        }
    }
    let request = Request::from_parts(parts, body);
    let let_in = request.extensions().get::<LetIn>().cloned();
    let answered = match via {
        Via::App(client, _) => crate::again::send(client, request).await.map_err(|error| why(&error)),
        Via::Router(mut sender) | Via::Crossing(mut sender) => {
            sender.send_request(request).await.map_err(|error| why(&error))
        }
    };
    let mut answer = match answered {
        Ok(answer) => answer,
        Err(error) => return not_answering(host, whom, said, &error),
    };
    held.answered();
    if answer.status() == StatusCode::SWITCHING_PROTOCOLS
        && let (Some(visitor_side), Some(protocol)) = (visitor_side, switch)
    {
        let app_side = hyper::upgrade::on(&mut answer);
        tokio::spawn(join(visitor_side, app_side, held, let_in));
        let (mut parts, _) = answer.into_parts();
        parts.version = visitor_version;
        strip_hop_by_hop(&mut parts.headers);
        parts.headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        parts.headers.insert(header::UPGRADE, protocol);
        return Response::from_parts(parts, Body::empty());
    }
    let (mut parts, body) = answer.into_parts();
    parts.version = visitor_version;
    strip_hop_by_hop(&mut parts.headers);
    Response::from_parts(
        parts,
        Body::new(body.map_frame(move |frame| {
            let _held = &held;
            frame
        })),
    )
}

/// The protocol a request asks to switch to (`Upgrade`, with `Connection: upgrade`), if it asks.
fn switch_asked(headers: &HeaderMap) -> Option<HeaderValue> {
    let asks = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|token| token.trim().eq_ignore_ascii_case("upgrade"));
    asks.then(|| headers.get(header::UPGRADE).cloned()).flatten()
}

/// An error and every error under it, as one line.
fn why(error: &dyn std::error::Error) -> String {
    let mut said = error.to_string();
    let mut under = error.source();
    while let Some(error) = under {
        said.push_str(": ");
        said.push_str(&error.to_string());
        under = error.source();
    }
    said
}

/// A 502 for a visitor whose request the app, or the router it moved to, did not answer, and why in the router's log.
fn not_answering(host: &str, whom: &str, said: &str, error: &str) -> Response {
    eprintln!("weft router: {host} not answered by {whom}: {error}");
    plain(StatusCode::BAD_GATEWAY, said)
}

/// Joins the visitor's connection to the app's once both have switched, copying each way until either closes, or
/// until the visitor would no longer be let in.
async fn join<H>(visitor: OnUpgrade, app: OnUpgrade, held: H, let_in: Option<LetIn>) {
    let (Ok(visitor), Ok(app)) = tokio::join!(visitor, app) else { return };
    let (mut visitor, mut app) = (TokioIo::new(visitor), TokioIo::new(app));
    // Either end going away is how a socket ends; there is nobody to tell.
    tokio::select! {
        _closed = tokio::io::copy_bidirectional(&mut visitor, &mut app) => {}
        () = LetIn::taken_back(let_in) => {}
    }
    drop(held);
}

/// Removes the hop-by-hop headers, and any the `Connection` header names.
fn strip_hop_by_hop(headers: &mut HeaderMap) {
    let named: Vec<String> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(',').map(|name| name.trim().to_ascii_lowercase()))
        .collect();
    for name in HOP_BY_HOP.iter().copied().map(str::to_owned).chain(named) {
        headers.remove(name.as_str());
    }
}

pub(crate) fn plain(status: StatusCode, message: &str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], format!("{message}\n")).into_response()
}
