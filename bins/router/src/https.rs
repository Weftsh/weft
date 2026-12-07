//! The HTTPS listener (decision 0018): each connection's certificate is picked by the name the browser asks
//! for, then its requests go through the same router as plain HTTP's, marked as having come over TLS. An edge server
//! first passes on the connections for apps on its team's other servers (decision 0086, `edge`).

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tower::ServiceExt;

use crate::edge::{Here, Passed};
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
    let acceptor = TlsAcceptor::from(Arc::new(config));
    let app = crate::router(Arc::clone(&state));
    let mut connections = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = stop.asked() => break,
        };
        while connections.try_join_next().is_some() {}
        let Ok((stream, peer)) = accepted else { continue };
        let (acceptor, app, state, mut stop) =
            (acceptor.clone(), app.clone(), Arc::clone(&state), stop.clone());
        connections.spawn(async move {
            // An edge server passes on a connection for an app on another server, and one an edge server passed here
            // names its visitor first (decision 0086).
            let Some(Here { stream, visitor, passed }) = crate::edge::open(&state, stream, peer).await else {
                return;
            };
            // A browser asking for a name this server has no certificate for is turned away here.
            let Ok(stream) = acceptor.accept(stream).await else { return };
            let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
                request.extensions_mut().insert(ConnectInfo::<SocketAddr>(visitor));
                request.extensions_mut().insert(Secure);
                if passed {
                    request.extensions_mut().insert(Passed);
                }
                app.clone().oneshot(request.map(Body::new))
            });
            // `with_upgrades`: a WebSocket switches protocol on the visitor's connection.
            let connection = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .with_upgrades();
            let mut connection = std::pin::pin!(connection);
            // A visitor who goes away mid-request is no error of the router's.
            tokio::select! {
                _closed = connection.as_mut() => return,
                () = stop.asked() => connection.as_mut().graceful_shutdown(),
            }
            let _closed = connection.await;
        });
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
}
