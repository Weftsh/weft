//! Telling the app who opened it (decision 0059): a request the router let in by GitHub sign-in gains the
//! `x-weft-identity` it signs with the server's own key, naming that person for this host for a minute; and a call one
//! app makes to another inside a private network (decision 0167) gains the `x-weft-caller` the server signs, naming the
//! deployment that called. Any the visitor or the app that called wrote is taken off first (`admitted`).

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use axum::http::HeaderValue;
use weft_adapter_crypto::IdentityKey;
use weft_contracts::{CallerClaims, IDENTITY_KEY_FILE, VisitorClaims};
use weft_ports::Signer as _;

use crate::state::RouterState;

/// The server's identity key, read from the data directory the first time a header is signed (and made there if
/// the agent has not made it yet). A key that cannot be read is tried again on the next request, and until then
/// the app is told nobody.
#[derive(Debug, Default)]
pub(crate) struct Identities {
    key: Mutex<Option<Arc<IdentityKey>>>,
}

impl Identities {
    fn key(&self, data_dir: &Path) -> Option<Arc<IdentityKey>> {
        let mut kept = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.is_none() {
            match IdentityKey::kept_at(&data_dir.join(IDENTITY_KEY_FILE)) {
                Ok(key) => *kept = Some(Arc::new(key)),
                Err(error) => {
                    tracing::error!(
                        path = IDENTITY_KEY_FILE,
                        %error,
                        "cannot read or make the key that says who asks, so apps are told nobody"
                    );
                }
            }
        }
        kept.clone()
    }
}

/// The identity header for `login`, let in by GitHub sign-in at `host`, signed with the server's key; none while the
/// key cannot be read.
pub(crate) fn person(state: &RouterState, host: &str, login: &str) -> Option<HeaderValue> {
    let key = state.identities.key(state.data_dir())?;
    let claims = VisitorClaims::github(login, host, state.clock.now().as_millis());
    HeaderValue::try_from(claims.encode(key.kid(), |signed| key.sign(signed))).ok()
}

/// The caller header for `claims`, signed with the server's key; none while the key cannot be read, when the app is
/// told nobody called, as with a visitor's identity.
pub(crate) fn caller(state: &RouterState, claims: &CallerClaims) -> Option<HeaderValue> {
    let key = state.identities.key(state.data_dir())?;
    HeaderValue::try_from(claims.encode(key.kid(), |signed| key.sign(signed))).ok()
}
