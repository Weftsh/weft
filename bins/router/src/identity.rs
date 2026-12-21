//! Telling the app who opened it (decision 0059): every request on its way to a build loses any `x-weft-identity`
//! the visitor sent, and one the router let in by GitHub sign-in gains the one it signs with the server's own key,
//! naming that person for this host for a minute. A call one app makes to another inside a private network (decision
//! 0167) loses any `x-weft-caller` it sent and gains the one the server signs, naming the deployment that called.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use axum::http::{HeaderMap, HeaderValue};
use weft_adapter_crypto::IdentityKey;
use weft_contracts::{CALLER_HEADER, CallerClaims, IDENTITY_HEADER, IDENTITY_KEY_FILE, VisitorClaims};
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
                    eprintln!("cannot read or make {IDENTITY_KEY_FILE}, so apps are told nobody: {error}");
                }
            }
        }
        kept.clone()
    }
}

/// Takes off whatever identity or caller the visitor sent, and for `person`, let in by GitHub sign-in at `host`, puts
/// on the one the server signs.
pub(crate) fn tell_app(state: &RouterState, host: &str, person: Option<&str>, headers: &mut HeaderMap) {
    headers.remove(IDENTITY_HEADER);
    headers.remove(CALLER_HEADER);
    headers.remove(crate::names::HOP_CALLER);
    let Some(login) = person else { return };
    let Some(key) = state.identities.key(state.data_dir()) else { return };
    let claims = VisitorClaims::github(login, host, state.clock.now().as_millis());
    let token = claims.encode(key.kid(), |signed| key.sign(signed));
    if let Ok(value) = HeaderValue::try_from(token) {
        headers.insert(IDENTITY_HEADER, value);
    }
}

/// The caller header for `claims`, signed with the server's key; none while the key cannot be read, when the app is
/// told nobody called, as with a visitor's identity.
pub(crate) fn caller(state: &RouterState, claims: &CallerClaims) -> Option<HeaderValue> {
    let key = state.identities.key(state.data_dir())?;
    HeaderValue::try_from(claims.encode(key.kid(), |signed| key.sign(signed))).ok()
}
