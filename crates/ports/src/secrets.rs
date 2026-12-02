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
