//! A build's framework cache (decision 0079): the folders its framework caches its work in, put back as the last
//! build kept them before the commands run, and kept again once they all succeed. A cache that cannot be put back
//! or kept is passed over, with a line in the build's log: the build goes on without it.

use weft_domain::DeploySpec;
use weft_domain::build_cache::framework_caches;
use weft_ports::BuildCacheError;

use crate::server_build::{BuildRequest, BuildTools};

/// Puts back each of the framework's cache folders the last build kept. What it gives back is the folders the
/// build may keep: never one on the way to which a link was found.
pub(crate) fn restore(request: &BuildRequest<'_>, tools: &BuildTools<'_>, spec: &DeploySpec) -> Vec<String> {
    let Some(cache) = tools.cache else { return Vec::new() };
    let mut kept = Vec::new();
    for path in paths(request, spec) {
        match cache.restore(request.workdir, &path) {
            Ok(true) => (tools.say)(&format!("put {path} back as the last build kept it")),
            Ok(false) => {}
            Err(error @ (BuildCacheError::Link(_) | BuildCacheError::Path(_))) => {
                (tools.say)(&error.to_string());
                continue;
            }
            Err(BuildCacheError::Io(why)) => (tools.say)(&format!("could not put {path} back: {why}")),
        }
        kept.push(path);
    }
    kept
}

/// Keeps each of `paths` for the next build.
pub(crate) fn keep(request: &BuildRequest<'_>, tools: &BuildTools<'_>, paths: &[String]) {
    let Some(cache) = tools.cache else { return };
    for path in paths {
        match cache.keep(request.workdir, path) {
            Ok(()) => {}
            Err(BuildCacheError::Io(why)) => {
                (tools.say)(&format!("could not keep {path} for the next build: {why}"));
            }
            Err(error) => (tools.say)(&error.to_string()),
        }
    }
}

/// The framework's cache folders, relative to the checkout: inside the project's root directory when it has one.
fn paths(request: &BuildRequest<'_>, spec: &DeploySpec) -> Vec<String> {
    framework_caches(spec.build.framework.as_deref())
        .iter()
        .map(|path| request.root.map_or_else(|| (*path).to_owned(), |root| format!("{root}/{path}")))
        .collect()
}
