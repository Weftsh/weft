//! The variables a revision's routes list, as its agent kept them beside its build (`<revision>.route-env.json`,
//! decision 0154), for its routes to fill where they send a request. A revision built before them has none, and its
//! routes fill nothing. Their values are never logged, nor anything they are filled into.

use std::collections::BTreeMap;
use std::path::Path;

/// What `builds` keeps for `revision`'s routes to fill; nothing when it keeps none or what it keeps cannot be read.
pub(crate) fn read(builds: &Path, revision: &str) -> BTreeMap<String, String> {
    let path = builds.join(format!("{revision}.route-env.json"));
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            eprintln!("{}: not a map of variables, so its routes fill none", path.display());
            BTreeMap::new()
        }),
        Err(_) => BTreeMap::new(),
    }
}
