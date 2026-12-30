//! The variables a revision's routes list, as its agent kept them beside its build (`<revision>.route-env.json`,
//! decision 0154), for its routes to fill where they send a request. A revision built before them has none, and its
//! routes fill nothing. Their values are never logged, nor anything they are filled into.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;

/// What `builds` keeps for `revision`'s routes to fill: nothing when it keeps none, or no map of variables. One that is
/// there and cannot be read is an error, which says the file and the reason: what it holds may be a key a route adds.
pub(crate) fn read(builds: &Path, revision: &str) -> Result<BTreeMap<String, String>, String> {
    let path = builds.join(format!("{revision}.route-env.json"));
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    Ok(serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let path = path.display();
        tracing::error!(revision, %path, "not a map of variables, so a revision's routes fill none");
        BTreeMap::new()
    }))
}
