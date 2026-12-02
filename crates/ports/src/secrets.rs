//! Sealing secrets before they are stored, and opening them when they are needed.

/// Encrypts and authenticates values. `context` binds a sealed value to where it belongs (a project and
/// a variable name): opening it under any other context fails, so a sealed value copied to another
/// project or name in the store is useless.
///
/// - `open(seal(v, c), c)` is `v`; opening with another context, or after any change to the sealed
///   bytes, fails.
/// - Sealing the same value twice gives different bytes (a fresh nonce each time).
pub trait Sealer: Send + Sync {
    fn seal(&self, value: &str, context: &str) -> Vec<u8>;

    fn open(&self, sealed: &[u8], context: &str) -> Result<String, OpenError>;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a sealed value does not open: it was changed, sealed for something else, or under another key")]
pub struct OpenError;

/// Signs and checks messages with a shared secret (HMAC), as GitHub signs its webhook deliveries.
///
/// - `verify(m, sign(m))` holds; any change to the message or the tag, or a tag made with another secret,
///   fails.
/// - `verify` takes as long whatever the tag, so timing reveals nothing about the right one.
pub trait MessageAuth: Send + Sync {
    fn sign(&self, message: &[u8]) -> Vec<u8>;

    fn verify(&self, message: &[u8], tag: &[u8]) -> bool;
}

/// Bearer tokens (preview bypass tokens): issued from the OS's randomness and kept only as digests, so a
/// copy of the store, or of a server's routing table, opens nothing.
///
/// - `issue` gives a printable token with at least 128 random bits, never the same twice.
/// - `digest` is the same for the same token, differs for different ones, and does not contain the token.
pub trait Tokens: Send + Sync {
    fn issue(&self) -> String;

    fn digest(&self, token: &str) -> String;
}
