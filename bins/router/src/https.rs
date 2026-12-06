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
use crate::tls::Certificates;

/// Marks a request that came over TLS.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Secure;

/// Accepts HTTPS connections on `listener` until the process stops.
pub async fn serve(listener: TcpListener, state: Arc<RouterState>, certificates: Arc<Certificates>) {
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
    loop {
        let Ok((stream, peer)) = listener.accept().await else { continue };
        let (acceptor, app, state) = (acceptor.clone(), app.clone(), Arc::clone(&state));
        tokio::spawn(async move {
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
            // A visitor who goes away mid-request is no error of the router's.
            let _closed = connection.await;
        });
    }
}
