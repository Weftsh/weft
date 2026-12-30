//! Forwarding a request to the app that serves it, on this server, or to the router it moved to, and its answer
//! back; and a connection the visitor and the app agree to switch to a WebSocket, joined end to end for as long as both
//! keep it open.

use std::net::IpAddr;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::{StatusCode, Version};
use axum::response::{IntoResponse, Response};
use http_body_util::BodyExt;
use hyper::upgrade::OnUpgrade;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo};
use weft_contracts::HostRoute;

use crate::admitted::Admitted;
use crate::entry::{self, WebSocket, off_the_connection};
use crate::forward::Sender;
use crate::kept_body::Kept;
use crate::names::{FORWARDED_FOR, FORWARDED_HOST, FORWARDED_PROTO};
use crate::opening::Paced;
use crate::origin_form::OriginForm;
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

/// Where a request goes on to.
enum Via<'a> {
    /// The app on this server at `127.0.0.1:<port>`, and the route that leads to it.
    App(&'a AppClient, &'a str, &'a HostRoute),
    /// Another of the team's routers, the one the app moved to (decision 0071), connected. It is sent the
    /// request whole, sign-in cookies and all: who may open the app is for that router to decide.
    Router(Sender),
    /// The router of another of the team's servers, over the channel between them, for a call to an app it runs
    /// (decision 0167), connected.
    Crossing(Sender),
    /// A service on this server that people open at an address (`service_hosts`), connected.
    Service(Sender),
}

/// Who a request was sent on to, once `Via` is used up: for what the log and the visitor are told of no answer.
enum Asked<'a> {
    App { at: &'a str, route: &'a HostRoute },
    MovedTo,
    RunsOn,
    Service,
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

/// Sends `request`, let in, to its app at `upstream`, for `path_and_query`: the one way a request reaches an app, so
/// none does with what is Weft's or a visitor's to keep on it (`admitted`). `held` is kept until the answer has gone
/// back, or, for a WebSocket, until the socket closes: the replica counts as busy and the app is not frozen while it is
/// in use.
pub(crate) async fn to_app<H: Held>(
    (client, upstream, route): (&AppClient, &str, &HostRoute),
    path_and_query: &str,
    host: &str,
    request: Admitted,
    held: H,
) -> Response {
    forward(Via::App(client, upstream, route), path_and_query, host, request.into_request(), held).await
}

/// Sends `request`, which the door let in, to the service `sender` is connected to. `held` is kept as an app's is.
pub(crate) async fn to_service<H: Held>(
    sender: Sender,
    path_and_query: &str,
    host: &str,
    request: Admitted,
    held: H,
) -> Response {
    forward(Via::Service(sender), path_and_query, host, request.into_request(), held).await
}

/// Sends a visitor's `request` on whole to the router its app moved to, saying who asked, and whether over HTTPS, in
/// the `X-Forwarded-*` headers.
pub(crate) async fn to_router(
    sender: Sender,
    path_and_query: &str,
    (host, secure): (&str, bool),
    visitor: Option<IpAddr>,
    mut request: Request,
) -> Response {
    say_forwarded(request.headers_mut(), (host, secure), visitor);
    forward(Via::Router(sender), path_and_query, host, request, ()).await
}

/// Sends an app's call, `request`, to the router of the server the app it calls runs on. When the call is to be `kept`,
/// its body goes only once that router begins to read it, and the whole call comes back beside an answer given without.
pub(crate) async fn crossing(
    sender: Sender,
    path_and_query: &str,
    host: &str,
    mut request: Request,
    kept: bool,
) -> (Response, Option<Request>) {
    say_forwarded(request.headers_mut(), (host, true), None);
    if !kept {
        return (forward(Via::Crossing(sender), path_and_query, host, request, ()).await, None);
    }
    let (request, kept) = Kept::of(request);
    kept.back(forward(Via::Crossing(sender), path_and_query, host, request, ()).await)
}

/// Says in `headers` what was asked and how, and by whom: only the address the router decided on, whatever the visitor
/// wrote there (decision 0056).
fn say_forwarded(headers: &mut HeaderMap, (host, secure): (&str, bool), visitor: Option<IpAddr>) {
    let forwarded = [
        (FORWARDED_HOST, Some(host.to_owned())),
        (FORWARDED_PROTO, Some(if secure { "https" } else { "http" }.to_owned())),
        (FORWARDED_FOR, visitor.map(|address| address.to_string())),
    ];
    for (name, value) in forwarded {
        if let Some(value) = value.and_then(|value| HeaderValue::try_from(value).ok()) {
            headers.insert(name, value);
        }
    }
}

/// Sends `request` on `via` for `path_and_query`, keeping the visitor's `Host`, and brings its answer back.
async fn forward<H: Held>(
    via: Via<'_>,
    path_and_query: &str,
    host: &str,
    request: Request,
    held: H,
) -> Response {
    let asked = match &via {
        Via::App(_, at, route) => Asked::App { at, route },
        Via::Router(_) => Asked::MovedTo,
        Via::Crossing(_) => Asked::RunsOn,
        Via::Service(_) => Asked::Service,
    };
    let uri = OriginForm::new(path_and_query).and_then(|form| match &via {
        Via::App(_, upstream, _) => form.at(upstream),
        Via::Router(_) | Via::Crossing(_) | Via::Service(_) => Some(form.alone()),
    });
    let (Some(uri), Ok(host_header)) = (uri, HeaderValue::from_str(host)) else {
        return plain(StatusCode::BAD_REQUEST, "That path cannot be passed on.");
    };
    let (mut parts, body) = request.into_parts();
    // A WebSocket is the one hop-by-hop thing passed on: both ends must agree to it.
    let websocket = parts.extensions.remove::<WebSocket>().is_some();
    let visitor_side = parts.extensions.remove::<OnUpgrade>().filter(|_| websocket);
    // Apps are spoken to in HTTP/1.1, and visitors answered in their own version, whatever the app replies in.
    let visitor_version = parts.version;
    parts.version = Version::HTTP_11;
    parts.uri = uri;
    // What the visitor's connection asked for is off already (`entry`); nothing the build put there is the router's.
    off_the_connection(&mut parts.headers, |_| true);
    // A request a visitor made names its host already; HTTP/1.1 needs it in one of the router's own too.
    parts.headers.entry(header::HOST).or_insert(host_header);
    if websocket {
        switch_to_a_websocket(&mut parts.headers);
    }
    let request = Request::from_parts(parts, body);
    let let_in = request.extensions().get::<LetIn>().cloned();
    let answered = match via {
        Via::App(client, ..) => crate::again::send(client, request).await.map_err(|error| why(&error)),
        Via::Router(mut sender) | Via::Crossing(mut sender) | Via::Service(mut sender) => {
            sender.send_request(request).await.map_err(|error| why(&error))
        }
    };
    let mut answer = match answered {
        Ok(answer) => answer,
        Err(error) => return not_answering(host, &asked, &error),
    };
    held.answered();
    if answer.status() == StatusCode::SWITCHING_PROTOCOLS {
        // To nothing else, and to nobody who did not ask: what followed would be neither's.
        let Some(visitor_side) = visitor_side.filter(|_| entry::names_a_websocket(answer.headers())) else {
            return not_answering(host, &asked, "it switched to a protocol it was not asked for");
        };
        let app_side = hyper::upgrade::on(&mut answer);
        tokio::spawn(join(visitor_side, app_side, held, let_in));
        let (mut parts, _) = answer.into_parts();
        parts.version = visitor_version;
        off_the_connection(&mut parts.headers, |_| false);
        switch_to_a_websocket(&mut parts.headers);
        return Response::from_parts(parts, Body::empty());
    }
    let (mut parts, body) = answer.into_parts();
    parts.version = visitor_version;
    off_the_connection(&mut parts.headers, |_| false);
    Response::from_parts(
        parts,
        Body::new(body.map_frame(move |frame| {
            let _held = &held;
            frame
        })),
    )
}

/// Says of the connection that it switches to a WebSocket, as a request for one and the answer that agrees both do.
fn switch_to_a_websocket(headers: &mut HeaderMap) {
    headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    headers.insert(header::UPGRADE, HeaderValue::from_static(entry::WEBSOCKET));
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

/// A 502 (503 from a service) for a visitor whose request whoever was `asked` did not answer, and why in the router's log.
fn not_answering(host: &str, asked: &Asked<'_>, error: &str) -> Response {
    let said = match asked {
        Asked::App { at, route } => {
            app_did_not_answer(host, route, at, error);
            "This app is not answering. It may be restarting: try again."
        }
        Asked::MovedTo => {
            tracing::error!(host, error, "the router an app moved to did not answer");
            "The server this app moved to is not answering: try again in a moment."
        }
        Asked::RunsOn => {
            tracing::error!(host, error, "the router of the server an app runs on did not answer");
            "The server this app runs on did not take the call: try again."
        }
        Asked::Service => {
            service_did_not_answer(host, error);
            return plain(StatusCode::SERVICE_UNAVAILABLE, crate::service_hosts::NOT_ANSWERING);
        }
    };
    plain(StatusCode::BAD_GATEWAY, said)
}

fn service_did_not_answer(host: &str, error: &str) {
    tracing::warn!(host, error, "a service did not answer at its address");
}

fn app_did_not_answer(host: &str, HostRoute { project, revision, .. }: &HostRoute, at: &str, error: &str) {
    tracing::warn!(host, project, revision, at, error, "an app did not answer");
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

pub(crate) fn plain(status: StatusCode, message: &str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], format!("{message}\n")).into_response()
}
