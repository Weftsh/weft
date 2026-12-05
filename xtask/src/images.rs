//! The tests of `weft-adapter-buildah` build real images with buildah (decision 0077), as whoever runs the gates:
//! root where the gates are root, rootless on GitHub's runners, whose images have buildah. Every image they build
//! is `FROM scratch`, so they need no registry. A laptop without buildah leaves that crate out, loudly; CI fails.

use crate::affected::Scope;
use crate::gates::{Mode, has_tool};

/// The crate whose tests build images.
pub(crate) const CRATE: &str = "weft-adapter-buildah";

/// The scope to test: without the crate on a laptop that has no buildah.
pub(crate) fn scope_for(scope: Scope, mode: Mode) -> Result<Scope, String> {
    if !scope.has(CRATE) || has_tool("buildah", &["--version"]) {
        return Ok(scope);
    }
    match mode {
        Mode::Local => {
            eprintln!(
                "  SKIPPED {CRATE}'s tests: buildah is not installed (`apt install buildah`). CI runs them."
            );
            Ok(scope.without(CRATE))
        }
        Mode::Ci => Err(format!("{CRATE} needs buildah in CI, and it is not installed")),
    }
}
