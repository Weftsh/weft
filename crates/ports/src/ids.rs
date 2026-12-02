//! New identifiers, injected so tests can predict them.

/// Hands out fresh ids such as `prj_8f3k2m`. Each call returns one never returned before.
pub trait Ids: Send + Sync {
    /// A new id starting with `prefix` and `_`, valid for the domain's id types.
    fn next(&self, prefix: &str) -> String;
}
