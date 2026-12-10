//! The HTTPS listener (decision 0018): each connection's certificate is picked by the name the browser asks
//! for, then its requests go through the same router as plain HTTP's, marked as having come over TLS. An edge server
//! first passes on the connections for apps on its team's other servers (decision 0086, `edge`). A connection that
//! asks for `hop.weft.internal` is another of the team's routers, bringing calls between their apps (decision 0167,
//! `crossing`) and the visitors it forwards here (`hopped`): it is taken only with a key this router's table lists.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use hyper::body::Incoming;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::LazyConfigAcceptor;
use tokio_rustls::server::TlsStream;
use tower::ServiceExt;

use crate::edge::{Here, Passed};
use crate::hop::HOP_NAME;
use crate::prefixed::Prefixed;
use crate::state::RouterState;
use crate::stopping::Stop;
use crate::tls::Certificates;

/// Marks a request that came over TLS.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Secure;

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
    // The provider is named, not left to the process: two in the build would make the default panic.
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider).with_safe_default_protocol_versions();
    let Ok(config) = config else {
        eprintln!("HTTPS is off: rustls has no protocol versions to offer");
        return;
    };
    let mut config = config.with_no_client_auth().with_cert_resolver(certificates);
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let visitors = Arc::new(config);
    let app = crate::router(Arc::clone(&state));
    let mut connections = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = stop.asked() => break,
        };
        while connections.try_join_next().is_some() {}
        let Some((stream, peer)) = crate::serving::taken(accepted).await else { continue };
        let (visitors, app, state, stop) =
            (Arc::clone(&visitors), app.clone(), Arc::clone(&state), stop.clone());
        connections.spawn(async move {
            // An edge server passes on a connection for an app on another server, and one an edge server passed here
            // names its visitor first (decision 0086).
            let Some(Here { stream, visitor, passed }) = crate::edge::open(&state, stream, peer).await else {
                return;
            };
            let acceptor = rustls::server::Acceptor::default();
            let Ok(start) = LazyConfigAcceptor::new(acceptor, stream).await else { return };
            let hop =
                start.client_hello().server_name().is_some_and(|asked| asked.eq_ignore_ascii_case(HOP_NAME));
            if hop && !passed {
                let Some(config) = crate::crossing::listening(&state) else { return };
                // A program without a key the table lists is turned away in the handshake.
                let Ok(stream) = start.into_stream(config).await else { return };
                return crossed(stream, state, app, peer, stop).await;
            }
            // A browser asking for a name this server has no certificate for is turned away here.
            let Ok(stream) = start.into_stream(visitors).await else { return };
            let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
                request.extensions_mut().insert(ConnectInfo::<SocketAddr>(visitor));
                request.extensions_mut().insert(Secure);
                if passed {
                    request.extensions_mut().insert(Passed);
                }
                app.clone().oneshot(request.map(Body::new))
            });
            crate::serving::connection(stream, service, stop).await;
        });
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}

/// Takes what another of the team's routers brings over `stream`, from the server whose key it proved itself with:
/// each call marked as made by the app it names, and each visitor's request it forwards here (a move's old server, an
/// edge server) as that visitor's, never passed on again.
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
    let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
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
        app.clone().oneshot(request.map(Body::new))
    });
    crate::serving::connection(stream, service, stop).await;
}
