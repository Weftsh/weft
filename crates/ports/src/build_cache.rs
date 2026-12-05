//! What a project's builds keep for the next one (decision 0079): one home for every command of a build, where
//! package managers keep what they fetch, and the framework's own cache in the project's folder (`.next/cache`),
//! put back before the commands run and kept again once the build succeeds.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildCacheError {
    /// A folder on the way to the framework's cache is a link: nothing is written or read through it, since a
    /// repository can commit `.next` as a link to anywhere.
    #[error("{0} is a link in the build, so its cache is neither put back nor kept")]
    Link(String),
    #[error("`{0}` is not a path inside the build's checkout")]
    Path(String),
    #[error("{0}")]
    Io(String),
}

pub trait BuildCache: Send + Sync {
    /// The folder every command of the build has as its home.
    fn home(&self) -> PathBuf;

    /// Puts back what was kept of the cache at `path` (relative to `checkout`, the build's checkout, such as
    /// `apps/web/.next/cache`), in place of anything there, owned as the checkout is. Whether anything was kept.
    /// No folder on the way, from the checkout down, may be a link.
    fn restore(&self, checkout: &Path, path: &str) -> Result<bool, BuildCacheError>;

    /// Keeps the cache at `path` in `checkout`, in place of what was kept before; when the build left none, what
    /// was kept stays. A link inside it is kept as the link, never as what it points to, and no folder on the way
    /// to it may be a link.
    fn keep(&self, checkout: &Path, path: &str) -> Result<(), BuildCacheError>;
}
