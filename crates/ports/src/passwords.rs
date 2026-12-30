//! Passwords, known only by their digests.

/// The digest of one password, salted and slow to make on purpose: what is kept in place of the password. Whoever has it
/// can guess at a weak password for as long as they like, so it never shows in a `{:?}`.
#[derive(Clone, PartialEq, Eq)]
pub struct PasswordDigest(String);

impl PasswordDigest {
    /// For an adapter of [`Passwords`] alone, of a text it made or has read: everything else asks one.
    pub fn read_by_its_adapter(text: String) -> Self {
        Self(text)
    }

    /// As it is written down in a setting.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for PasswordDigest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PasswordDigest(<hidden>)")
    }
}

/// Makes digests of passwords, and checks passwords against them.
///
/// - `is(p, digest(p))` holds, and no other password's digest does it for `p`.
/// - Two digests of one password differ (a fresh salt each time), and neither contains it.
/// - `read` takes what `digest` made, and refuses any text `is` could not check a password against: so a password put
///   where its digest belongs is refused, not kept.
/// - `digest` and `is` are slow and take memory on purpose: neither is for an async thread.
pub trait Passwords: Send + Sync {
    fn digest(&self, password: &str) -> Result<PasswordDigest, NoDigest>;

    fn read(&self, text: &str) -> Result<PasswordDigest, NotADigest>;

    fn is(&self, password: &str, digest: &PasswordDigest) -> bool;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("no digest could be made: the operating system gave no randomness for its salt")]
pub struct NoDigest;

/// Says nothing of the text, which may be the password itself.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("this is no digest a password can be checked against")]
pub struct NotADigest;
