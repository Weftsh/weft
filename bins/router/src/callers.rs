//! The caller ports (decision 0167): one on the server's loopback for each app in a team's network, which the agent
//! lists in `callers.json` and forwards the app's calls to `<project>.internal` to. The router listens on each for the
//! revision the agent names, marking every request that comes in on it as that app's (`calls::Caller`), and says in
//! `callers-held.json` which it listens on, for the agent to wait for before it forwards anything there: a port is only
//! ever forwarded once its listener is that app's (`specs/tla/CallerPorts.tla`).
//!
//! The agent lists the ports apps reach their services on in the same file (decision 2051), one for each app and
//! service. They are held and said the same way, and what comes in on one is no request (`services`).
//!
//! A port the agent no longer lists, or lists for another revision or service, is let go at once. The router binds on a timer, so
//! a port another process holds (the router before it, while it stops) is bound as soon as it is free.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use hyper::body::Incoming;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tower::ServiceExt;
use weft_contracts::{CALLERS_FILE, CALLERS_HELD_FILE, CallerPort, CallerPorts, ServiceCallerPort};

use crate::calls::Caller;
use crate::kept_body::CalledOn;
use crate::serving::{connection, taken};
use crate::state::RouterState;
use crate::stopping::Stop;
use crate::watched::Watched;

/// How often the router looks at what the agent asks for: a new app's calls wait at most this for their port.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// What a port is listened on for: what comes in on it is taken for this and nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
enum For {
    /// The calls of the app running this revision.
    Calls(String),
    /// One app's connections to one service.
    Service(ServiceCallerPort),
}

/// The ports listened on, each with what it is for and the task that takes its connections.
type Held = BTreeMap<u16, (For, JoinHandle<()>)>;

/// Each port the agent lists, with what it is for.
fn listed(wanted: &CallerPorts) -> Vec<(u16, For)> {
    let calls = wanted.ports.iter().map(|want| (want.port, For::Calls(want.revision.clone())));
    let services = wanted.services.iter().map(|want| (want.port, For::Service(want.clone())));
    calls.chain(services).collect()
}

/// Keeps a listener on each caller port the agent lists until the router is asked to stop, when it lets every one go.
pub async fn keep(state: Arc<RouterState>, mut stop: Stop) {
    let (asked, mut held, mut told, mut failed) =
        (Watched::<CallerPorts>::default(), Held::new(), None, BTreeSet::new());
    loop {
        let wanted = asked.current(&state.data_dir().join(CALLERS_FILE));
        apply(&state, &wanted, &mut held, &mut failed, &stop).await;
        let holding = holding(&held);
        if told.as_ref() != Some(&holding) && tell(state.data_dir().to_owned(), holding.clone()).await {
            told = Some(holding);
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

/// Lets go of each port the agent no longer asks for as it was held, then listens on each it asks for and is not
/// listened on. A port that cannot be bound is tried again next time, and said once.
async fn apply(
    state: &Arc<RouterState>,
    wanted: &CallerPorts,
    held: &mut Held,
    failed: &mut BTreeSet<u16>,
    stop: &Stop,
) {
    let wanted = listed(wanted);
    held.retain(|port, (used_for, task)| {
        let kept = wanted.iter().any(|(listed, wants)| listed == port && wants == used_for);
        if !kept {
            task.abort();
        }
        kept
    });
    for (port, wants) in wanted {
        if held.contains_key(&port) {
            continue;
        }
        match TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await {
            Ok(listener) => {
                failed.remove(&port);
                let state = Arc::clone(state);
                let task = match wants.clone() {
                    For::Calls(revision) => {
                        tokio::spawn(accept(listener, state, Caller { revision, from: None }, stop.clone()))
                    }
                    For::Service(listed) => tokio::spawn(crate::services::accept(listener, state, listed)),
                };
                held.insert(port, (wants, task));
            }
            Err(error) => {
                if failed.insert(port) {
                    say_not_held(port, &wants, &error);
                }
            }
        }
    }
}

fn say_not_held(port: u16, wants: &For, error: &std::io::Error) {
    match wants {
        For::Calls(revision) => tracing::error!(revision, port, %error, "cannot listen for an app's calls"),
        For::Service(ServiceCallerPort { project, service, revision, .. }) => {
            tracing::error!(project, service, revision, port, %error, "cannot listen for an app's service");
        }
    }
}

/// Takes the calls of the app running `caller`'s revision, each marked as its own, until the task is let go (when
/// the connections it took carry on to their end) or the router stops (when they close once answered).
pub(crate) async fn accept(listener: TcpListener, state: Arc<RouterState>, caller: Caller, stop: Stop) {
    let head = state.waits.head;
    let app = crate::router(state);
    loop {
        let Some((stream, from)) = taken(listener.accept().await).await else { continue };
        let (app, caller, stop) = (app.clone(), caller.clone(), stop.clone());
        let called_on = CalledOn::new(&stream);
        tokio::spawn(async move {
            let service = hyper::service::service_fn(move |mut request: hyper::Request<Incoming>| {
                request.extensions_mut().insert(ConnectInfo::<SocketAddr>(from));
                request.extensions_mut().insert(caller.clone());
                if let Some(called_on) = &called_on {
                    request.extensions_mut().insert(called_on.clone());
                }
                app.clone().oneshot(request.map(Body::new))
            });
            connection(stream, service, stop, head).await;
        });
    }
}

fn holding(held: &Held) -> CallerPorts {
    let mut holding = CallerPorts::default();
    for (port, (used_for, _)) in held {
        match used_for {
            For::Calls(revision) => {
                holding.ports.push(CallerPort { port: *port, revision: revision.clone() });
            }
            For::Service(listed) => holding.services.push(listed.clone()),
        }
    }
    holding
}

/// Writes what the router listens on whole, so the agent never reads half of it.
fn write_held(data_dir: &Path, holding: &CallerPorts) -> std::io::Result<()> {
    let temp = data_dir.join(format!(".{CALLERS_HELD_FILE}.tmp"));
    std::fs::write(&temp, serde_json::to_vec(holding).map_err(std::io::Error::other)?)?;
    std::fs::rename(temp, data_dir.join(CALLERS_HELD_FILE))
}

/// Writes what is held for the agent, off the threads that answer requests; whether it was written.
async fn tell(data_dir: PathBuf, holding: CallerPorts) -> bool {
    let path = CALLERS_HELD_FILE;
    match tokio::task::spawn_blocking(move || write_held(&data_dir, &holding)).await {
        Ok(Ok(())) => return true,
        Ok(Err(error)) => tracing::error!(path, %error, "cannot write the ports held for calls"),
        Err(error) => tracing::error!(path, %error, "the write of the ports held for calls stopped"),
    }
    false
}

#[cfg(test)]
#[path = "callers_tests.rs"]
mod tests;
