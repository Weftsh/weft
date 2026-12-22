//! The caller ports (decision 0167): one on the server's loopback for each app in a team's network, which the agent
//! lists in `callers.json` and forwards the app's calls to `<project>.internal` to. The router listens on each for the
//! revision the agent names, marking every request that comes in on it as that app's (`calls::Caller`), and says in
//! `callers-held.json` which it listens on, for the agent to wait for before it forwards anything there: a port is only
//! ever forwarded once its listener is that app's (`specs/tla/CallerPorts.tla`).
//!
//! A port the agent no longer lists, or lists for another revision, is let go at once. The router binds on a timer, so
//! a port another process holds (the router before it, while it stops) is bound as soon as it is free, and one whose
//! listener ended, by a panic most likely, is taken up again: the app's every call would otherwise be refused, with
//! `callers-held.json` saying that the port is held, until the app was deployed again.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use hyper::body::Incoming;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tower::ServiceExt;
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPort, CallerPorts};

use crate::calls::Caller;
use crate::serving::{connection, taken};
use crate::state::RouterState;
use crate::stopping::Stop;
use crate::watched::Watched;

/// How often the router looks at what the agent asks for: a new app's calls wait at most this for their port.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// The ports listened on, each with the revision it is for and the task that takes its connections.
type Held = BTreeMap<u16, (String, JoinHandle<()>)>;

/// Keeps a listener on each caller port the agent lists until the router is asked to stop, when it lets every one go.
pub async fn keep(state: Arc<RouterState>, mut stop: Stop) {
    let (asked, mut held, mut told, mut failed) =
        (Watched::<CallerPorts>::default(), Held::new(), None, BTreeSet::new());
    loop {
        let wanted = asked.current(&state.data_dir().join(CALLERS_FILE));
        apply(&state, &wanted, &mut held, &mut failed, &stop).await;
        let holding = holding(&held);
        if told.as_ref() != Some(&holding) {
            let (dir, written) = (state.data_dir().to_owned(), holding.clone());
            match tokio::task::spawn_blocking(move || write_held(&dir, &written)).await {
                Ok(Ok(())) => told = Some(holding),
                Ok(Err(error)) => eprintln!("cannot write {CALLERS_HELD_FILE}: {error}"),
                Err(error) => eprintln!("the write of {CALLERS_HELD_FILE} stopped: {error}"),
            }
        }
        tokio::select! {
            () = stop.asked() => break,
            () = tokio::time::sleep(LOOK_EVERY) => {}
        }
    }
    for (_, task) in held.into_values() {
        task.abort();
    }
}

/// Lets go of each port the agent no longer asks for as it was held, and of each whose listener ended, then listens on
/// each it asks for and is not listened on. A port that cannot be bound is tried again next time, and said once.
async fn apply(
    state: &Arc<RouterState>,
    wanted: &CallerPorts,
    held: &mut Held,
    failed: &mut BTreeSet<u16>,
    stop: &Stop,
) {
    held.retain(|port, (revision, task)| {
        let asked = wanted.ports.iter().any(|want| want.port == *port && want.revision == *revision);
        let ended = task.is_finished();
        if asked && ended {
            // Never `eprintln!`, which panics on a full disk: that may be what ended it, and would end this too.
            let _unsaid = writeln!(
                std::io::stderr(),
                "the listener for {revision}'s calls on port {port} ended: the router listens there again"
            );
        }
        if !asked {
            task.abort();
        }
        asked && !ended
    });
    for want in &wanted.ports {
        if held.contains_key(&want.port) {
            continue;
        }
        match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, want.port))).await {
            Ok(listener) => {
                failed.remove(&want.port);
                let caller = Caller { revision: want.revision.clone(), from: None };
                let task = tokio::spawn(accept(listener, Arc::clone(state), caller, stop.clone()));
                held.insert(want.port, (want.revision.clone(), task));
            }
            Err(error) => {
                if failed.insert(want.port) {
                    eprintln!("cannot listen for {}'s calls on port {}: {error}", want.revision, want.port);
                }
            }
        }
    }
}

/// Takes the calls of the app running `caller`'s revision, each marked as its own, until the task is let go (when
/// the connections it took carry on to their end) or the router stops (when they close once answered).
async fn accept(listener: TcpListener, state: Arc<RouterState>, caller: Caller, stop: Stop) {
    let app = crate::router(state);
    loop {
        let Some((stream, from)) = taken(listener.accept().await).await else { continue };
        let (app, caller, stop) = (app.clone(), caller.clone(), stop.clone());
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
                request.extensions_mut().insert(ConnectInfo::<SocketAddr>(from));
                request.extensions_mut().insert(caller.clone());
                app.clone().oneshot(request.map(Body::new))
            });
            connection(stream, service, stop).await;
        });
    }
}

fn holding(held: &Held) -> CallerPorts {
    let ports = held
        .iter()
        .map(|(port, (revision, _))| CallerPort { port: *port, revision: revision.clone() })
        .collect();
    CallerPorts { ports }
}

/// Writes what the router listens on whole, so the agent never reads half of it.
fn write_held(data_dir: &Path, holding: &CallerPorts) -> std::io::Result<()> {
    let temp = data_dir.join(format!(".{CALLERS_HELD_FILE}.tmp"));
    std::fs::write(&temp, serde_json::to_vec(holding).map_err(std::io::Error::other)?)?;
    std::fs::rename(temp, data_dir.join(CALLERS_HELD_FILE))
}

#[cfg(test)]
#[path = "callers_tests.rs"]
mod tests;
