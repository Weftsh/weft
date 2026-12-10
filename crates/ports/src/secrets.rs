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

/// A short name for one of the control plane's secret keys (decision 0176), made from the key by a one-way function:
/// it says which key sealed or signed something, and nothing of the key itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyId(String);

impl KeyId {
    /// An id as it is kept: 1 to 32 lowercase letters, digits and hyphens; `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let fits = (1..=32).contains(&text.len())
            && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        fits.then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for KeyId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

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

/// A key pair made for one server: the public half for its `authorized_keys`, the private half for the
/// control plane alone, which seals it before keeping it (decision 0016).
#[derive(Clone, PartialEq, Eq)]
pub struct SshKeyPair {
    /// OpenSSH's one-line form: `ssh-ed25519 AAAA… <comment>`.
    pub public: String,
    /// The private half, as the matching `RemoteShell` adapter reads it. Never shown.
    pub private: String,
}

impl std::fmt::Debug for SshKeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshKeyPair").field("public", &self.public).finish_non_exhaustive()
    }
}

/// Makes SSH key pairs.
///
/// - Every pair is new: no two `generate` calls give the same key.
/// - `public` is one line OpenSSH reads in `authorized_keys`, ending with `comment`.
pub trait SshKeys: Send + Sync {
    fn generate(&self, comment: &str) -> SshKeyPair;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_id_is_short_and_plain() {
        for id in ["a", "0f3c9a2b", "ephemeral", &"k".repeat(32)] {
            assert_eq!(KeyId::parse(id).map(|id| id.to_string()), Some(id.to_owned()));
        }
        for id in ["", "0F3C", "a b", "k/1", &"k".repeat(33)] {
            assert_eq!(KeyId::parse(id), None, "{id}");
        }
    }
}
