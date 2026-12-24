//! A server's key through a change of the secret key (decision 0176): which of the control plane's keys signed the key
//! an agent calls with, written down for the status, and the server's key under the new one, handed back while it still
//! calls with the old. An install key (decision 0180) is answered the same way, with the server's own key.

use std::time::Instant;

use axum::http::HeaderValue;
use axum::response::Response;
use weft_application::ServerKeys;
use weft_contracts::SERVER_KEY_HEADER;
use weft_domain::ServerKey;
use weft_ports::{KeyId, KeyedServers, MessageAuth};

use crate::state::{AppState, Stores};

/// A server's key the control plane signed, and what follows from which key signed it.
#[derive(Debug)]
pub(super) struct Called {
    pub(super) key: ServerKey,
    /// The control plane's key that signed it, where it holds its keys as a ring (it started with a secret key).
    under: Option<KeyId>,
    /// The server's key under the key now used, for a key signed under the one a switched control plane leaves, or
    /// for an install key.
    rekeyed: Option<String>,
    /// When the install an install key was made for happened; `None` for the server's own key.
    pub(super) install: Option<u64>,
}

/// Who a key says its holder is, if the control plane signed it under a key it holds: a server's own key, or an
/// install key, which is answered with the server's own.
pub(super) fn checked<S: Stores>(state: &AppState<S>, token: &str) -> Option<Called> {
    let Some(keys) = &state.secret_keys else {
        let keys = ServerKeys { auth: state.server_keys.as_ref() };
        if let Some(key) = keys.check(token) {
            return Some(Called { key, under: None, rekeyed: None, install: None });
        }
        return installing(&keys, token);
    };
    let ring = ServerKeys { auth: keys.server_keys.as_ref() };
    let Some((key, under)) = ring.check_keyed(token) else { return installing(&ring, token) };
    Some(Called { key, under: Some(under), rekeyed: ring.rekey(token), install: None })
}

/// An install key the control plane signed, with the server's own key to hand back for it.
fn installing<M: MessageAuth + ?Sized>(keys: &ServerKeys<'_, M>, token: &str) -> Option<Called> {
    let install = keys.check_install(token)?;
    let rekeyed = Some(keys.issue(&install.team, &install.server));
    Some(Called { key: install.holder(), under: None, rekeyed, install: Some(install.stamp) })
}

/// Writes down which key the server called with, when it is due: what the status counts, so the operator knows when
/// every server has its new key. A failed write is left for the next call; the call itself goes on.
pub(super) async fn record<S: Stores>(state: &AppState<S>, called: &Called) {
    let (Some(keys), Some(under)) = (&state.secret_keys, &called.under) else { return };
    let server = &called.key.server;
    let now = Instant::now();
    if !keys.recorded.due(server, under, now) {
        return;
    }
    match state.servers.key_server(server, under).await {
        Ok(true) => keys.recorded.wrote(server, under, now),
        // A server with no record of its own has nothing to write it on.
        Ok(false) => {}
        Err(error) => {
            tracing::warn!(%server, %under, %error, "which secret key a server called with is written on a later call");
        }
    }
}

/// The server's key under the new key, in the answer's header, while it calls with its key under the old one.
pub(super) fn hand_over(called: &Called, response: &mut Response) {
    let Some(new) = called.rekeyed.as_deref() else { return };
    if let Ok(value) = HeaderValue::from_str(new) {
        response.headers_mut().insert(SERVER_KEY_HEADER, value);
    }
}
