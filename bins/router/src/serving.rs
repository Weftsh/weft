//! Serving visitors' connections, on both listeners: each connection's requests go to the router, and once the router
//! stops taking connections, each closes as soon as its request is answered.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tower::ServiceExt;

use crate::connections::{Counted, let_in};
use crate::state::RouterState;
use crate::stopping::{DRAIN, Stop};

/// How long a connection taken but not yet asked anything has, once the router stops, for its first request: well
/// inside the drain, and long enough for a TLS handshake and a request from across the world.
const FIRST_REQUEST_WITHIN: Duration = Duration::from_secs(DRAIN.as_secs() / 2);

/// The most files the process may have open, each connection one: what Weft's units ask of systemd (decision 0204).
const OPEN_FILES: u64 = 65_536;

/// Raises how many files this process may have open to what its server allows it, up to [`OPEN_FILES`], where the
/// unit that started it left systemd's own 1,024: one written before Weft's units asked for more, or by hand.
pub fn raise_open_files() {
    use rustix::process::{Resource, getrlimit, setrlimit};
    let mut limit = getrlimit(Resource::Nofile);
    let most = limit.maximum.map_or(OPEN_FILES, |hard| hard.min(OPEN_FILES));
    if limit.current.is_some_and(|now| now < most) {
        limit.current = Some(most);
        if let Err(error) = setrlimit(Resource::Nofile, limit) {
            tracing::warn!(%error, "this process may have few connections open: raising its limit failed");
        }
    }
}

/// Accepts plain HTTP connections on `listener` until `stop` is asked for, then lets the listener go and returns once
/// every connection it took has closed.
pub async fn serve_until(listener: TcpListener, state: Arc<RouterState>, mut stop: Stop) {
    let app = crate::router(Arc::clone(&state));
    let mut connections = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = stop.asked() => break,
        };
        while connections.try_join_next().is_some() {}
        let Some((stream, visitor)) = taken(accepted).await else { continue };
        let Some(place) = let_in(&state, visitor.ip()) else { continue };
        let (app, stop, head) = (app.clone(), stop.clone(), state.waits.head);
        connections.spawn(async move {
            let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
                request.extensions_mut().insert(ConnectInfo::<SocketAddr>(visitor));
                app.clone().oneshot(request.map(Body::new))
            });
            connection(Counted::new(stream, place), service, stop, head).await;
        });
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}

/// A connection accepted, or none: a visitor gone before it was taken is passed over, and anything else (out of file
/// descriptors, say) is waited out for a moment, as axum's own loop does, rather than tried again at once. Each write
/// on it leaves at once (`TCP_NODELAY`): a proxied answer is its head and then its body, and with Nagle's algorithm
/// on the body would wait for the visitor's acknowledgement of the head, which a visitor delays by up to 40 ms.
pub(crate) async fn taken(
    accepted: std::io::Result<(TcpStream, SocketAddr)>,
) -> Option<(TcpStream, SocketAddr)> {
    match accepted {
        Ok((stream, peer)) => {
            if let Err(error) = stream.set_nodelay(true) {
                tracing::warn!(%peer, %error, "cannot turn Nagle's algorithm off for a connection");
            }
            Some((stream, peer))
        }
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::ConnectionReset
            ) =>
        {
            None
        }
        Err(error) => {
            tracing::error!(%error, "cannot take a connection");
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            None
        }
    }
}

/// Serves one visitor's connection until it closes, or until the router is asked to stop, when it closes once its
/// request is answered. hyper closes a connection that has not yet been asked anything at once when told to stop, so a
/// visitor whose connection was taken a moment before, with the request on its way, would be turned away: such a
/// connection is first given a moment for its request (decision 0115). Each request's head has
/// `head_within`.
pub(crate) async fn connection<I, S>(io: I, service: S, mut stop: Stop, head_within: Duration)
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    S: hyper::service::Service<
            hyper::Request<Incoming>,
            Response = axum::response::Response,
            Error = Infallible,
        > + Send
        + 'static,
    S::Future: Send + 'static,
{
    let (asked, first) = (Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()));
    let service = {
        let (asked, first) = (Arc::clone(&asked), Arc::clone(&first));
        hyper::service::service_fn(move |request| {
            if !asked.swap(true, Ordering::Relaxed) {
                first.notify_one();
            }
            hyper::service::Service::call(&service, request)
        })
    };
    // hyper holds a head to its limit only with a timer to measure it by. `with_upgrades`: a WebSocket switches
    // protocol on the visitor's connection, and once switched, no head is waited for.
    let connection = hyper::server::conn::http1::Builder::new()
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(head_within)
        .serve_connection(TokioIo::new(io), service)
        .with_upgrades();
    let mut connection = std::pin::pin!(connection);
    // A visitor who goes away mid-request is no error of the router's.
    tokio::select! {
        _closed = connection.as_mut() => return,
        () = stop.asked() => {}
    }
    if !asked.load(Ordering::Relaxed) {
        tokio::select! {
            _closed = connection.as_mut() => return,
            () = first.notified() => {}
            () = tokio::time::sleep(FIRST_REQUEST_WITHIN) => {}
        }
    }
    connection.as_mut().graceful_shutdown();
    let _closed = connection.await;
}

/// A connection to `address` (another router, or the server an edge passes a connection on to), each write on it
/// leaving at once, as on every connection the router takes.
pub(crate) async fn connect(address: SocketAddr) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect(address).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// How long a connection between two servers is silent before the system asks whether the other is still there, and
/// how often and how many times it asks before the connection ends: two minutes after a server went, all told.
const SILENT_FOR: Duration = Duration::from_secs(60);
const ASKED_EVERY: Duration = Duration::from_secs(10);
const ASKED_TIMES: u32 = 6;

/// Has `stream`, a connection to another server, end when that server is gone: one that lost its power or its network
/// says nothing, and an idle connection would be kept open for it for ever.
pub(crate) fn ends_with_its_server(stream: &TcpStream) {
    use rustix::net::sockopt;
    let set = sockopt::set_socket_keepalive(stream, true)
        .and_then(|()| sockopt::set_tcp_keepidle(stream, SILENT_FOR))
        .and_then(|()| sockopt::set_tcp_keepintvl(stream, ASKED_EVERY))
        .and_then(|()| sockopt::set_tcp_keepcnt(stream, ASKED_TIMES));
    if let Err(error) = set {
        tracing::warn!(%error, "cannot have a connection to another server end with it");
    }
}

#[cfg(test)]
#[path = "serving_tests.rs"]
mod tests;
