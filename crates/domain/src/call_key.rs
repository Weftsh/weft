//! A server's call key (decision 0181): a key pair the agent makes in its data folder and signs every call with. The
//! control plane binds one public key to each server and admits its calls only when signed with it. Signing and
//! checking are a port's job, keeping what is bound a store's; what is signed, how a signature is written, how long it
//! counts and which key a call may bind are decided here, as `specs/tla/CallKey.tla` models them.

use crate::InstallStamps;
use crate::base64url;

/// How far a signature's time may be from the control plane's clock, either way, for the call to count: five minutes.
pub const FRESH_FOR_MS: u64 = 5 * 60 * 1000;

/// The header a call carries its public key in, `ed25519:<hex>`.
pub const KEY_HEADER: &str = "x-weft-call-key";

/// The header a call carries its time and signature in, as `CallSignature::write` writes them.
pub const SIGNATURE_HEADER: &str = "x-weft-call-signature";

/// One call, as its signature covers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call<'a> {
    /// `GET`, `POST`, ...
    pub method: &'a str,
    /// The path and query the call was sent to, as the control plane receives it.
    pub path: &'a str,
    /// The caller's clock, in milliseconds since the Unix epoch, when it signed.
    pub at_ms: u64,
    /// The SHA-256 of the body, in lowercase hexadecimal (that of nothing, for a call without one).
    pub body_sha256: &'a str,
    /// The `Authorization` header it carries: who it says it is.
    pub authorization: &'a str,
}

impl Call<'_> {
    /// What the agent signs: what it is for, then the call a line each, so no other signature reads as a call's.
    pub fn message(&self) -> Vec<u8> {
        let Self { method, path, at_ms, body_sha256, authorization } = self;
        format!("weft agent call v1\n{method}\n{path}\n{at_ms}\n{body_sha256}\n{authorization}").into_bytes()
    }
}

/// A call's signature as it travels: when it was signed and the signature, `<milliseconds>.<base64url>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSignature {
    pub at_ms: u64,
    pub signature: Vec<u8>,
}

impl CallSignature {
    pub fn write(&self) -> String {
        format!("{}.{}", self.at_ms, base64url::encode(&self.signature))
    }

    /// The time and signature a header carries, or `None` for anything not written as one.
    pub fn read(text: &str) -> Option<Self> {
        let (at, signature) = text.split_once('.')?;
        if at.is_empty() || !at.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let signature = base64url::decode(signature).filter(|signature| !signature.is_empty())?;
        Some(Self { at_ms: at.parse().ok()?, signature })
    }

    /// Whether it was signed within `FRESH_FOR_MS` of `now_ms`, before or after.
    pub fn fresh(&self, now_ms: u64) -> bool {
        self.at_ms.abs_diff(now_ms) <= FRESH_FOR_MS
    }
}

/// Why a store refuses a call with a server's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// An install key whose install the server's own key has been used since, or one older than the install bound.
    Spent,
    /// An install key whose install bound another key: someone else called first with a copy of it.
    Taken,
    /// The server's own key, unsigned, on a server whose key is bound.
    Unsigned,
    /// The server's own key signed with a key that is not the one bound.
    OtherKey,
}

/// What a store keeps for a server: its install stamps (decision 0180) and the call key bound to it, with the install
/// it was bound for (`key_for`: 0 for none, or a key the server's own key bound before any install key was signed).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Binding {
    pub stamps: InstallStamps,
    pub key: Option<String>,
    pub key_for: u64,
}

impl Binding {
    /// What follows from an install key stamped `stamp`, signed with `key`. A newer install than the one bound binds
    /// `key` while no own key has been used since it; the same install with the same key is answered again; with
    /// another key it is taken; anything else is spent.
    pub fn admit_install(&self, stamp: u64, key: &str) -> Result<Self, Refused> {
        let used = InstallStamps { used: self.stamps.used.max(stamp), ..self.stamps };
        if self.key_for < stamp && self.stamps.accepts(stamp) {
            return Ok(Self { stamps: used, key: Some(key.to_owned()), key_for: stamp });
        }
        match &self.key {
            Some(bound) if self.key_for == stamp && bound == key => Ok(Self { stamps: used, ..self.clone() }),
            Some(_) if self.key_for == stamp => Err(Refused::Taken),
            _ => Err(Refused::Spent),
        }
    }

    /// What follows from the server's own key, signed with `presented` (`None`: unsigned). With no key bound it is
    /// admitted, and binds the key it is signed with; with one bound, only signed with it. Admitted, it seals every
    /// install key accepted so far.
    pub fn own_key(&self, presented: Option<&str>) -> Result<Self, Refused> {
        let stamps = self.stamps.own_key_used();
        match (&self.key, presented) {
            (None, None) => Ok(Self { stamps, ..self.clone() }),
            (None, Some(key)) => Ok(Self { stamps, key: Some(key.to_owned()), key_for: self.stamps.used }),
            (Some(bound), Some(key)) if bound == key => Ok(Self { stamps, ..self.clone() }),
            (Some(_), None) => Err(Refused::Unsigned),
            (Some(_), Some(_)) => Err(Refused::OtherKey),
        }
    }
}

#[cfg(test)]
#[path = "call_key_tests.rs"]
mod tests;
