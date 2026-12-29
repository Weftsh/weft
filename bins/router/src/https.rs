//! The HTTPS listener (decision 0018): each connection's certificate is picked by the name the browser asks
//! for, then its requests go through the same router as plain HTTP's, marked as having come over TLS. An edge server
//! first passes on the connections for apps on its team's other servers (decision 0086, `edge`). A connection that
//! asks for `hop.weft.internal` is another of the team's routers, bringing calls between their apps (decision 0167,
//! `crossing`), its apps' connections to services here (`services_across`) and the visitors it forwards here
//! (`hopped`): it is taken only with a key this router's table lists.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderValue, Response, header};
use hyper::body::Incoming;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::LazyConfigAcceptor;
use tokio_rustls::server::TlsStream;
use tower::ServiceExt;

use crate::connections::{Counted, let_in};
use crate::edge::{Here, Passed};
use crate::hop::HOP_NAME;
use crate::prefixed::Prefixed;
use crate::state::RouterState;
use crate::stopping::Stop;
use crate::tls::Certificates;

/// Marks a request that came over TLS.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Secure;

/// What every answer a visitor had over HTTPS here tells the browser, unless the deploy or the app set it themselves
/// (decision 0183): to come back to this name over HTTPS alone for two years, as Vercel tells it of a custom domain.
/// It says nothing of the names below this one, which may be served elsewhere, and is never sent over plain HTTP,
/// where a browser would ignore it.
pub(crate) const TRANSPORT_SECURITY: &str = "max-age=63072000";

/// A connection whose TLS handshake is done.
enum Shaken<S> {
    /// A visitor's, with the certificate for the name it asked for.
    Visitor(TlsStream<S>),
    /// Another of the team's routers', proven by a key this router's table lists.
    Router(TlsStream<S>),
}

/// Accepts HTTPS connections on `listener` until the process stops.
pub async fn serve(listener: TcpListener, state: Arc<RouterState>, certificates: Arc<Certificates>) {
    serve_until(listener, state, certificates, Stop::never()).await;
}

/// Accepts HTTPS connections on `listener` until `stop` is asked for, then lets the listener go and returns once
/// every connection it took has closed, each as soon as its request is answered.
pub async fn serve_until(
    listener: TcpListener,
    state: Arc<RouterState>,
    certificates: Arc<Certificates>,
    mut stop: Stop,
) {
    let Some(visitors) = for_visitors(certificates) else {
        tracing::error!("HTTPS is off: rustls has no protocol versions to offer");
        return;
    };
    let app = crate::router(Arc::clone(&state));
    let mut connections = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = stop.asked() => break,
        };
        while connections.try_join_next().is_some() {}
        let Some((stream, peer)) = crate::serving::taken(accepted).await else { continue };
        let Some(place) = let_in(&state, peer.ip()) else { continue };
        let (visitors, app, state, stop) =
            (Arc::clone(&visitors), app.clone(), Arc::clone(&state), stop.clone());
        connections.spawn(async move {
            // An edge server passes on a connection for an app on another server, and one an edge server passed here
            // names its visitor first (decision 0086).
            let Some(Here { stream, visitor, passed }) = crate::edge::open(&state, stream, peer).await else {
                return;
            };
            let stream = match shaken(&state, stream, visitors, passed, state.waits.handshake).await {
                Some(Shaken::Visitor(stream)) => stream,
                Some(Shaken::Router(stream)) => return crossed(stream, state, app, peer, stop).await,
                None => return,
            };
            let head = state.waits.head;
            let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
                request.extensions_mut().insert(ConnectInfo::<SocketAddr>(visitor));
                request.extensions_mut().insert(Secure);
                if passed {
                    request.extensions_mut().insert(Passed);
                }
                let answered = app.clone().oneshot(request.map(Body::new));
                async move { answered.await.map(strict) }
            });
            crate::serving::connection(Counted::new(stream, place), service, stop, head).await;
        });
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}

/// `response` with `TRANSPORT_SECURITY`, where the deploy's headers or the app gave it none of its own.
fn strict(mut response: Response<Body>) -> Response<Body> {
    let headers = response.headers_mut();
    headers.entry(header::STRICT_TRANSPORT_SECURITY).or_insert(HeaderValue::from_static(TRANSPORT_SECURITY));
    response
}

/// What a visitor's handshake is answered with: the certificate for the name it asks for, and HTTP/1.1.
fn for_visitors(certificates: Arc<Certificates>) -> Option<Arc<rustls::ServerConfig>> {
    // The provider is named, not left to the process: two in the build would make the default panic.
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config =
        rustls::ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions().ok()?;
    let mut config = config.with_no_client_auth().with_cert_resolver(certificates);
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Some(Arc::new(config))
}

/// The TLS handshake on `stream`, given `within` to end: a connection that asks for `hop.weft.internal`, and was not
/// passed here by an edge server, is another of the team's routers; any other is a visitor's. None once the handshake
/// fails or runs out of time.
async fn shaken<S>(
    state: &RouterState,
    stream: S,
    visitors: Arc<rustls::ServerConfig>,
    passed: bool,
    within: Duration,
) -> Option<Shaken<S>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let shaking = async {
        let start = LazyConfigAcceptor::new(rustls::server::Acceptor::default(), stream).await.ok()?;
        let hop =
            start.client_hello().server_name().is_some_and(|asked| asked.eq_ignore_ascii_case(HOP_NAME));
        if hop && !passed {
            // A program without a key the table lists is turned away in the handshake.
            let config = crate::crossing::listening(state)?;
            return start.into_stream(config).await.ok().map(Shaken::Router);
        }
        // A browser asking for a name this server has no certificate for is turned away here.
        start.into_stream(visitors).await.ok().map(Shaken::Visitor)
    };
    tokio::time::timeout(within, shaking).await.ok().flatten()
}

/// Takes what another of the team's routers brings over `stream`, from the server whose key it proved itself with:
/// each connection it asks for to a service here, each call marked as made by the app it names, and each visitor's
/// request it forwards here (a move's old server, an edge server) as that visitor's, never passed on again.
async fn crossed(
    stream: TlsStream<Prefixed<TcpStream>>,
    state: Arc<RouterState>,
    app: axum::Router,
    peer: SocketAddr,
    stop: Stop,
) {
    let Some(from) = crate::crossing::from(&state, stream.get_ref().1.peer_certificates(), peer.ip()) else {
        return;
    };
    crate::serving::ends_with_its_server(stream.get_ref().0.inner());
    let head = state.waits.head;
    let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
        let (state, from, app) = (Arc::clone(&state), from.clone(), app.clone());
        async move {
            if let Some(asked) = crate::services_across::asked(&mut request) {
                return Ok(crate::services_across::answer(state, asked, from.server).await);
            }
            match crate::hopped::taken(&state, &mut request, &from) {
                Some(forwarded) => {
                    request.extensions_mut().insert(ConnectInfo::<SocketAddr>(forwarded.visitor));
                    if forwarded.secure {
                        request.extensions_mut().insert(Secure);
                    }
                    request.extensions_mut().insert(Passed);
                }
                None => {
                    let caller = crate::crossing::caller(&mut request, &from);
                    request.extensions_mut().insert(ConnectInfo::<SocketAddr>(peer));
                    request.extensions_mut().insert(Secure);
                    request.extensions_mut().insert(caller);
                }
            }
            app.oneshot(request.map(Body::new)).await
        }
    });
    crate::serving::connection(stream, service, stop, head).await;
}

#[cfg(test)]
#[path = "https_tests.rs"]
mod tests;
