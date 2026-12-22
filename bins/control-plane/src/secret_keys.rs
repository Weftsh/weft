//! `WEFT_SECRET_KEY` and the key beside it while it changes (decision 0176): every key the control plane derives from
//! the secret key (the sealer, the keys that sign servers' and apps' keys, the signer of grants) as a ring of the keys
//! it holds, and what it was told to do with values sealed under a key it no longer holds.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use weft_adapter_crypto::{Ed25519Signer, HmacSha256, SecretKey, XChaChaSealer};
use weft_application::key_ring::{KeyPhase, KeyRing, Keyed};
use weft_domain::ServerId;
use weft_ports::{KeyId, MessageAuth, Sealer, Signer};

/// What servers' keys are signed for, so their key is derived apart from every other (decision 0041).
const SERVER_KEYS: &str = "weft server keys v1";
/// And apps' keys, apart from servers' (decision 0057).
const APP_KEYS: &str = "weft app keys v1";
/// And the proofs a team publishes that a custom domain is its own (decision 0182).
const DOMAIN_PROOFS: &str = weft_domain::domain_proof::PURPOSE;
/// And the fingerprints of requests sent with an idempotency key (decision 0031), which are kept in the clear.
const FINGERPRINTS: &str = "weft idempotency fingerprints v1";
/// And what an MCP client is given to bring back, a question's state and a task's name (decision 0238).
const MCP_STATES: &str = "weft mcp request states v1";

pub const KEY: &str = "WEFT_SECRET_KEY";
pub const NEXT: &str = "WEFT_SECRET_KEY_NEXT";
pub const BEFORE: &str = "WEFT_SECRET_KEY_BEFORE";
pub const LOST: &str = "WEFT_SECRET_KEY_LOST";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretKeyError {
    #[error("{0} must be 64 hexadecimal characters (32 bytes): make one with `openssl rand -hex 32`")]
    Malformed(&'static str),
    #[error(
        "{0} is set without WEFT_SECRET_KEY: a change of the secret key starts from the key the values are under"
    )]
    Alone(&'static str),
    #[error(
        "WEFT_SECRET_KEY_NEXT and WEFT_SECRET_KEY_BEFORE are both set: a control plane accepts the next key or has \
         switched to it, never both (decision 0176)"
    )]
    Both,
    #[error("{0} is WEFT_SECRET_KEY itself: make another with `openssl rand -hex 32`")]
    Same(&'static str),
    #[error("WEFT_SECRET_KEY_LOST must be 1 or 0, not {0:?}")]
    BadLost(String),
}

/// The keys a control plane started with a secret key holds, each kind a ring.
pub struct SecretKeys {
    pub sealer: Arc<KeyRing<dyn Sealer>>,
    pub server_keys: Arc<KeyRing<dyn MessageAuth>>,
    pub app_keys: Arc<KeyRing<dyn MessageAuth>>,
    pub domain_proofs: Arc<KeyRing<dyn MessageAuth>>,
    pub fingerprints: Arc<KeyRing<dyn MessageAuth>>,
    pub mcp_states: Arc<KeyRing<dyn MessageAuth>>,
    pub signer: Arc<KeyRing<dyn Signer>>,
    /// The operator said to start though some values are under no key it holds (`WEFT_SECRET_KEY_LOST`): they stay
    /// as they are, unread, and are counted.
    pub lost: bool,
    /// What this control plane last wrote down of the key each server calls with.
    pub recorded: Recorded,
}

impl std::fmt::Debug for SecretKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretKeys").field("keys", &self.sealer).field("lost", &self.lost).finish()
    }
}

/// Every key one secret key derives.
struct Derived {
    id: KeyId,
    sealer: XChaChaSealer,
    servers: HmacSha256,
    apps: HmacSha256,
    proofs: HmacSha256,
    fingerprints: HmacSha256,
    mcp_states: HmacSha256,
    signer: Ed25519Signer,
}

impl Derived {
    fn of(name: &'static str, hex: &str) -> Result<Self, SecretKeyError> {
        let key = SecretKey::parse(hex).map_err(|_| SecretKeyError::Malformed(name))?;
        Ok(Self {
            id: key.id().clone(),
            sealer: XChaChaSealer::under(&key),
            servers: HmacSha256::of(&key, SERVER_KEYS),
            apps: HmacSha256::of(&key, APP_KEYS),
            proofs: HmacSha256::of(&key, DOMAIN_PROOFS),
            fingerprints: HmacSha256::of(&key, FINGERPRINTS),
            mcp_states: HmacSha256::of(&key, MCP_STATES),
            signer: Ed25519Signer::derived_from(&key),
        })
    }
}

impl SecretKeys {
    /// The keys `WEFT_SECRET_KEY` (`key`) and the variables beside it in `env` give; `None` with no secret key, for a
    /// control plane that keeps nothing past its own life.
    pub fn from_env(
        key: Option<&str>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Self>, SecretKeyError> {
        let set = |name| env(name).filter(|value| !value.trim().is_empty());
        let (next, before) = (set(NEXT), set(BEFORE));
        let lost = lost(env(LOST).as_deref())?;
        let Some(key) = key else {
            return match (next, before) {
                (Some(_), _) => Err(SecretKeyError::Alone(NEXT)),
                (None, Some(_)) => Err(SecretKeyError::Alone(BEFORE)),
                (None, None) => Ok(None),
            };
        };
        let own = Derived::of(KEY, key)?;
        let (phase, other) = match (next, before) {
            (Some(_), Some(_)) => return Err(SecretKeyError::Both),
            (Some(next), None) => (KeyPhase::Accepting, Some(Derived::of(NEXT, &next)?)),
            (None, Some(before)) => (KeyPhase::Switched, Some(Derived::of(BEFORE, &before)?)),
            (None, None) => (KeyPhase::Settled, None),
        };
        if other.as_ref().is_some_and(|other| other.id == own.id) {
            return Err(SecretKeyError::Same(if phase == KeyPhase::Accepting { NEXT } else { BEFORE }));
        }
        Ok(Some(Self::held(phase, own, other, lost)))
    }

    fn held(phase: KeyPhase, own: Derived, other: Option<Derived>, lost: bool) -> Self {
        let (own, other) = (Split::of(own), other.map(Split::of));
        let other = other.as_ref();
        Self {
            sealer: Arc::new(ring(phase, own.sealer(), other.map(Split::sealer))),
            server_keys: Arc::new(ring(phase, own.servers(), other.map(Split::servers))),
            app_keys: Arc::new(ring(phase, own.apps(), other.map(Split::apps))),
            domain_proofs: Arc::new(ring(phase, own.proofs(), other.map(Split::proofs))),
            fingerprints: Arc::new(ring(phase, own.fingerprints(), other.map(Split::fingerprints))),
            mcp_states: Arc::new(ring(phase, own.mcp_states(), other.map(Split::mcp_states))),
            signer: Arc::new(ring(phase, own.signer(), other.map(Split::signer))),
            lost,
            recorded: Recorded::default(),
        }
    }

    pub fn phase(&self) -> KeyPhase {
        self.sealer.phase()
    }
}

/// How long a record this control plane wrote stands before it writes it again: another control plane may have written
/// another key for the server since, from a call made with it.
pub const RECORD_AGAIN: Duration = Duration::from_secs(60);

/// The key each server last called with, as this control plane last wrote it down and when, so a record is written when
/// it changes and once a minute otherwise, never on every call.
#[derive(Debug, Default)]
pub struct Recorded(Mutex<HashMap<ServerId, (KeyId, Instant)>>);

impl Recorded {
    /// Whether `server`'s record is due to be written, now that it called with `key`.
    pub fn due(&self, server: &ServerId, key: &KeyId, now: Instant) -> bool {
        let written = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        written.get(server).is_none_or(|(was, at)| was != key || now.duration_since(*at) >= RECORD_AGAIN)
    }

    /// Notes that `server`'s record was written, and forgets every one that is due again anyway, so that what is held is
    /// the servers calling in, not every server there ever was.
    pub fn wrote(&self, server: &ServerId, key: &KeyId, now: Instant) {
        let mut written = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        written.retain(|_, (_, at)| now.duration_since(*at) < RECORD_AGAIN);
        written.insert(server.clone(), (key.clone(), now));
    }
}

/// One secret key's derived keys, shared by the rings that hold them.
struct Split {
    id: KeyId,
    sealer: Arc<dyn Sealer>,
    servers: Arc<dyn MessageAuth>,
    apps: Arc<dyn MessageAuth>,
    proofs: Arc<dyn MessageAuth>,
    fingerprints: Arc<dyn MessageAuth>,
    mcp_states: Arc<dyn MessageAuth>,
    signer: Arc<dyn Signer>,
}

impl Split {
    fn of(derived: Derived) -> Self {
        Self {
            id: derived.id,
            sealer: Arc::new(derived.sealer),
            servers: Arc::new(derived.servers),
            apps: Arc::new(derived.apps),
            proofs: Arc::new(derived.proofs),
            fingerprints: Arc::new(derived.fingerprints),
            mcp_states: Arc::new(derived.mcp_states),
            signer: Arc::new(derived.signer),
        }
    }

    fn sealer(&self) -> Keyed<dyn Sealer> {
        Keyed::new(self.id.clone(), Arc::clone(&self.sealer))
    }

    fn servers(&self) -> Keyed<dyn MessageAuth> {
        Keyed::new(self.id.clone(), Arc::clone(&self.servers))
    }

    fn apps(&self) -> Keyed<dyn MessageAuth> {
        Keyed::new(self.id.clone(), Arc::clone(&self.apps))
    }

    fn proofs(&self) -> Keyed<dyn MessageAuth> {
        Keyed::new(self.id.clone(), Arc::clone(&self.proofs))
    }

    fn fingerprints(&self) -> Keyed<dyn MessageAuth> {
        Keyed::new(self.id.clone(), Arc::clone(&self.fingerprints))
    }

    fn mcp_states(&self) -> Keyed<dyn MessageAuth> {
        Keyed::new(self.id.clone(), Arc::clone(&self.mcp_states))
    }

    fn signer(&self) -> Keyed<dyn Signer> {
        Keyed::new(self.id.clone(), Arc::clone(&self.signer))
    }
}

fn ring<K: ?Sized>(phase: KeyPhase, using: Keyed<K>, other: Option<Keyed<K>>) -> KeyRing<K> {
    match (phase, other) {
        (KeyPhase::Accepting, Some(other)) => KeyRing::accepting(using, other),
        (KeyPhase::Switched, Some(other)) => KeyRing::switched(using, other),
        _ => KeyRing::settled(using),
    }
}

/// `WEFT_SECRET_KEY_LOST`: off unless it says on.
fn lost(value: Option<&str>) -> Result<bool, SecretKeyError> {
    match value.map(str::trim) {
        None | Some("" | "0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(other) => Err(SecretKeyError::BadLost(other.to_owned())),
    }
}

#[cfg(test)]
#[path = "secret_keys_tests.rs"]
mod tests;
