//! The tests of `weft-adapter-buildah` build real images with buildah (decision 0077), as whoever runs the gates:
//! root where the gates are root, rootless on GitHub's runners, whose images have buildah, each behind the wall pasta
//! gives a build. Every image they build starts from one made of the machine's own programs or from nothing, so they
//! need no registry. A laptop without buildah or pasta leaves that crate out, loudly; CI fails.

use crate::affected::Scope;
use crate::gates::{Mode, has_tool};

/// The crate whose tests build images.
pub(crate) const CRATE: &str = "weft-adapter-buildah";

/// The scope to test: without the crate on a laptop that has no buildah.
pub(crate) fn scope_for(scope: Scope, mode: Mode) -> Result<Scope, String> {
    let missing: Vec<&str> =
        ["buildah", "pasta"].into_iter().filter(|tool| !has_tool(tool, &["--version"])).collect();
    if !scope.has(CRATE) || missing.is_empty() {
        return Ok(scope);
    }
    let missing = missing.join(" and ");
    match mode {
        Mode::Local => {
            eprintln!(
                "  SKIPPED {CRATE}'s tests: {missing} not installed (`apt install buildah passt`). CI runs them."
            );
            Ok(scope.without(CRATE))
        }
        Mode::Ci => Err(format!("{CRATE} needs buildah and pasta in CI, and {missing} is not installed")),
    }
}
