//! `control-plane-down.feature`: the control plane stopped for real, its address refusing every connection, while
//! the server's agent and router carry on with what it last sent them; then started again on the same address with
//! the same state.

use std::os::fd::AsFd;
use std::sync::Arc;

use cucumber::when;
use weft_contracts::ErrorCode;
use weft_control_plane::{AppState, InMemory, router};

use super::held::{Words, note_words};
use super::https::ANSWERED_WITHIN;
use super::time_that_ran::Limit;
use crate::world::Weft;

/// The control plane's HTTP server, as a scenario may stop it.
#[derive(Debug)]
pub(crate) struct Serving {
    stop: tokio::sync::oneshot::Sender<()>,
    served: tokio::task::JoinHandle<()>,
    /// A copy of its listening socket, to shut once it has stopped (`stopped`). Held as a stream because std's
    /// `shutdown` is a stream's, and it shuts any socket.
    socket: std::net::TcpStream,
    words: Words,
}

impl Serving {
    /// What servers say of their apps, and whether it was answered.
    pub(super) fn words(&self) -> &Words {
        &self.words
    }
}

/// The control plane while it is down: its port held by a socket that is bound but not listening, so a connection
/// to it is refused at once and nothing else is given the port before it comes back.
#[derive(Debug)]
pub(crate) struct Down(tokio::net::TcpSocket);

/// A socket bound to `address` beside the control plane's listener, sharing its port (`SO_REUSEPORT`), to hold it
/// while the control plane is down. Never with `SO_REUSEADDR`: Linux lets two sockets that both set it share a port
/// while neither listens, and every listener Rust's standard library binds sets it, so any listener bound to the port
/// by number could take it while the control plane was down, and answer (once, "something still answers"). `weft
/// dev` hands its app such a port, from a bind to port 0 that it lets go of.
pub(crate) fn hold(address: std::net::SocketAddr) -> tokio::net::TcpSocket {
    bound(address).unwrap_or_else(|e| panic!("{address} could not be held beside its listener: {e}"))
}

/// A socket bound to `address` that shares its port (`SO_REUSEPORT`) and does not listen yet.
pub(super) fn bound(address: std::net::SocketAddr) -> std::io::Result<tokio::net::TcpSocket> {
    let v4 = address.is_ipv4();
    let socket = if v4 { tokio::net::TcpSocket::new_v4() } else { tokio::net::TcpSocket::new_v6() }?;
    socket.set_reuseport(true)?;
    socket.bind(address)?;
    Ok(socket)
}

/// A listener for a control plane that may go down. It shares its port (`SO_REUSEPORT`), so the socket that holds the
/// port while it is down is bound beside it before it stops, and the port is never free: once it was, between the
/// listener going and that socket's bind, and another scenario binding port 0 was given it. Linux gives port 0 only
/// ports nothing holds, so no other socket shares this one.
pub(crate) fn listener() -> tokio::net::TcpListener {
    shared_listener(std::net::SocketAddr::from(([127, 0, 0, 1], 0))).unwrap()
}

/// A listener at `address` that shares its port (`SO_REUSEPORT`) with a socket `hold` binds beside it before it
/// stops: the control plane's, or a router of the pool's that a scenario fails.
pub(crate) fn shared_listener(address: std::net::SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    bound(address)?.listen(1024)
}

/// Serves `state` on `listener` until a scenario stops it. A scenario that never does leaves it serving, as a
/// control plane that never goes down does.
pub(crate) fn serve(listener: tokio::net::TcpListener, state: AppState<InMemory>) -> Serving {
    serve_app(listener, router(state).layer(axum::middleware::from_fn(crate::answers::held)))
}

fn serve_app(listener: tokio::net::TcpListener, app: axum::Router) -> Serving {
    let words = Words::default();
    let app = app.layer(axum::middleware::from_fn_with_state(words.clone(), note_words));
    let socket =
        listener.as_fd().try_clone_to_owned().expect("a copy of the control plane's listening socket");
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let stopped = async move {
        if stopped.await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    // Shut down gracefully: it stops taking connections and closes the idle ones it keeps for its callers, so
    // nothing reaches it through a connection made before.
    let served = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(stopped)
            .await
            .expect("the control plane stopped serving");
    });
    Serving { stop, served, socket: std::net::TcpStream::from(socket), words }
}

fn address(world: &Weft) -> std::net::SocketAddr {
    let api = world.api.as_deref().expect("the control plane never ran");
    api.trim_start_matches("http://").parse().expect("the control plane's address")
}

#[when("the control plane goes down")]
async fn goes_down(world: &mut Weft) {
    stop(world).await;
}

/// Stops the control plane, holding its port so nothing else is given it.
async fn stop(world: &mut Weft) {
    let address = address(world);
    let serving = world.serving.take().expect("the control plane is not running");
    world.down = Some(stopped(serving, address).await);
}

/// Stops `serving` at `address` as its process ending would: its port held, and its listening socket shut, not only
/// closed. Agents and apps start processes all the time, and a child forked a moment before holds a copy of every
/// descriptor until it runs its program, which would keep the socket listening, and answering, until then.
async fn stopped(serving: Serving, address: std::net::SocketAddr) -> Down {
    let socket = hold(address);
    let _ = serving.stop.send(());
    Limit::of(ANSWERED_WITHIN)
        .wait_for(serving.served)
        .await
        .unwrap_or_else(|_| panic!("the control plane still had a connection open after {ANSWERED_WITHIN:?}"))
        .expect("the control plane's task failed");
    serving.socket.shutdown(std::net::Shutdown::Read).expect("the control plane's listening socket shuts");
    let refused = tokio::net::TcpStream::connect(address).await;
    assert!(refused.is_err(), "something still answers at {address}");
    Down(socket)
}

#[when("the server cannot reach the control plane")]
async fn cannot_reach(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let turn = tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap();
    let error = turn.expect_err("the server reached a control plane that is down");
    assert_eq!(error.code, ErrorCode::Unavailable, "{error:?}");
}

#[when("the control plane comes back")]
async fn comes_back(world: &mut Weft) {
    let Down(socket) = world.down.take().expect("the control plane is not down");
    let listener = socket.listen(1024).unwrap();
    let state = *world.control_plane.clone().expect("the control plane never ran");
    world.serving = Some(serve(listener, state));
}

/// The control plane stopped and started again on its address with `state`: its stores as they were, and whatever
/// else `state` holds (its secret keys, say).
pub(crate) async fn started_again(world: &mut Weft, state: AppState<InMemory>) {
    stop(world).await;
    world.control_plane = Some(Box::new(state));
    comes_back(world).await;
}

#[cfg(test)]
#[path = "down_tests.rs"]
mod tests;
