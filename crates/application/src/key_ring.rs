//! The keys of one kind a control plane holds while its secret key changes (decision 0176, `specs/tla/SecretKey.tla`).
//!
//! Every key the control plane uses is derived from `WEFT_SECRET_KEY`: the sealer, the keys that sign servers' and
//! apps' keys, and the signer of grants. While the secret key changes, the control plane holds two of each, and a
//! ring of them stands where one stood: it seals and signs under one, and opens and checks under both. Which one it
//! seals under is its phase, set by the keys it was started with:
//!
//! - **Settled**: one key, before any change and once one has ended.
//! - **Accepting**: `WEFT_SECRET_KEY_NEXT` beside its own key. It still seals and signs under its own, so a control
//!   plane that has not been told of the next key yet can open all it makes.
//! - **Switched**: the new key in `WEFT_SECRET_KEY`, the one before in `WEFT_SECRET_KEY_BEFORE`. It seals and signs
//!   under the new one, and alone seals again what is under the key before.

use std::sync::Arc;

use weft_ports::{KeyId, MessageAuth, OpenError, Sealer, Signer};

/// Where a control plane stands in a change of its secret key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPhase {
    Settled,
    Accepting,
    Switched,
}

impl KeyPhase {
    /// As the status and the logs say it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Settled => "settled",
            Self::Accepting => "accepting",
            Self::Switched => "switched",
        }
    }
}

/// One key, by its id.
pub struct Keyed<K: ?Sized> {
    pub id: KeyId,
    pub key: Arc<K>,
}

impl<K: ?Sized> std::fmt::Debug for Keyed<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keyed").field("id", &self.id).finish_non_exhaustive()
    }
}

impl<K: ?Sized> Keyed<K> {
    pub fn new(id: KeyId, key: Arc<K>) -> Self {
        Self { id, key }
    }
}

/// The keys of one kind, and which one is used.
pub struct KeyRing<K: ?Sized> {
    phase: KeyPhase,
    using: Keyed<K>,
    other: Option<Keyed<K>>,
}

impl<K: ?Sized> std::fmt::Debug for KeyRing<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyRing")
            .field("phase", &self.phase)
            .field("using", &self.using.id)
            .field("other", &self.other.as_ref().map(|other| &other.id))
            .finish_non_exhaustive()
    }
}

impl<K: ?Sized> KeyRing<K> {
    /// One key.
    pub fn settled(key: Keyed<K>) -> Self {
        Self { phase: KeyPhase::Settled, using: key, other: None }
    }

    /// Its own key, used, and the next one, accepted.
    pub fn accepting(own: Keyed<K>, next: Keyed<K>) -> Self {
        Self { phase: KeyPhase::Accepting, using: own, other: Some(next) }
    }

    /// The new key, used, and the one before, accepted.
    pub fn switched(new: Keyed<K>, before: Keyed<K>) -> Self {
        Self { phase: KeyPhase::Switched, using: new, other: Some(before) }
    }

    pub fn phase(&self) -> KeyPhase {
        self.phase
    }

    /// The key it seals and signs under.
    pub fn using(&self) -> &KeyId {
        &self.using.id
    }

    /// The key the change moves away from: its own while accepting, the one before once switched, none when settled.
    pub fn leaving(&self) -> Option<&KeyId> {
        match self.phase {
            KeyPhase::Settled => None,
            KeyPhase::Accepting => Some(&self.using.id),
            KeyPhase::Switched => self.other.as_ref().map(|other| &other.id),
        }
    }

    /// Every key it holds, the one it uses first.
    pub fn ids(&self) -> Vec<&KeyId> {
        self.keys().map(|keyed| &keyed.id).collect()
    }

    /// The key it holds under `id`, if it holds one.
    pub fn held(&self, id: &KeyId) -> Option<&Keyed<K>> {
        self.keys().find(|keyed| &keyed.id == id)
    }

    /// The key a build of a revision gives its app: the one recorded for the revision while it is held, so a revision
    /// built again keeps its app's key, and the one now used for anything else.
    pub fn for_build(&self, recorded: Option<&KeyId>) -> &Keyed<K> {
        recorded.and_then(|id| self.held(id)).unwrap_or(&self.using)
    }

    /// The key a revision's app holds, for what is sent to it: the one recorded for it while it is held. One with
    /// none recorded was built before keys were, under the key a switched control plane moves away from, or under
    /// the one used before any switch.
    pub fn given(&self, recorded: Option<&KeyId>) -> &Keyed<K> {
        match (recorded, self.phase) {
            (Some(id), _) => self.held(id).unwrap_or(&self.using),
            (None, KeyPhase::Switched) => self.other.as_ref().unwrap_or(&self.using),
            (None, _) => &self.using,
        }
    }

    fn keys(&self) -> impl Iterator<Item = &Keyed<K>> {
        std::iter::once(&self.using).chain(&self.other)
    }
}

impl<S: Sealer + ?Sized> KeyRing<S> {
    /// The value, and the key it was sealed under.
    pub fn open_keyed(&self, sealed: &[u8], context: &str) -> Result<(String, &KeyId), OpenError> {
        self.keys()
            .find_map(|keyed| keyed.key.open(sealed, context).ok().map(|value| (value, &keyed.id)))
            .ok_or(OpenError)
    }
}

impl<S: Sealer + ?Sized> Sealer for KeyRing<S> {
    fn seal(&self, value: &str, context: &str) -> Vec<u8> {
        self.using.key.seal(value, context)
    }

    fn open(&self, sealed: &[u8], context: &str) -> Result<String, OpenError> {
        self.open_keyed(sealed, context).map(|(value, _)| value)
    }
}

impl<M: MessageAuth + ?Sized> KeyRing<M> {
    /// The key `tag` was made under, if any it holds made it.
    pub fn signed_under(&self, message: &[u8], tag: &[u8]) -> Option<&KeyId> {
        self.keys().find(|keyed| keyed.key.verify(message, tag)).map(|keyed| &keyed.id)
    }
}

impl<M: MessageAuth + ?Sized> MessageAuth for KeyRing<M> {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.using.key.sign(message)
    }

    fn verify(&self, message: &[u8], tag: &[u8]) -> bool {
        self.signed_under(message, tag).is_some()
    }
}

impl<G: Signer + ?Sized> KeyRing<G> {
    /// The public key of every key it holds, the one it signs under first: a router accepts a grant under any of them.
    pub fn public_keys(&self) -> Vec<String> {
        self.keys().map(|keyed| keyed.key.public_key()).collect()
    }
}

impl<G: Signer + ?Sized> Signer for KeyRing<G> {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.using.key.sign(message)
    }

    fn public_key(&self) -> String {
        self.using.key.public_key()
    }
}

#[cfg(test)]
#[path = "key_ring_tests.rs"]
mod tests;
