//! A framework's build hooked as Vercel hooks it (decision 0147): what the hook needs is put in the project's folder
//! before the build's commands run, and the routes it left go before those of the build output it wrote.

use std::path::Path;

use weft_domain::{DeploySpec, RefusedSource};
use weft_ports::{ConfigError, RepoFiles};

use crate::server_build::BuildTools;

/// What the build's hook needs, put in place before its commands run.
pub(crate) fn put(tools: &BuildTools<'_>, spec: &DeploySpec, dir: &Path) -> Result<(), String> {
    let Some(hook) = spec.build.hook else { return Ok(()) };
    let put = tools.hooks.ok_or_else(|| format!("this server cannot put {hook:?}'s build hook in place"))?;
    put(hook, dir)
}

/// The routes the hook left, before the build output's own, as Vercel's builder plugin writes them into its
/// `config.json`; and, where Vercel's routing would refuse a source of theirs, what it left out, as it does.
pub(crate) fn routes(
    tools: &BuildTools<'_>,
    files: &dyn RepoFiles,
    spec: &mut DeploySpec,
) -> Result<(), ConfigError> {
    let Some(hook) = spec.build.hook else { return Ok(()) };
    let Some(hooked) = tools.detector.hooked_routes(files, hook)? else { return Ok(()) };
    if let Some(built) = spec.output.as_mut() {
        built.routes.splice(0..0, hooked.routes);
    }
    let note = match hooked.refused {
        None => return Ok(()),
        Some(RefusedSource::Redirect(source)) => format!(
            "{source} is not a source Vercel's routing reads, so, as on Vercel, none of the site's redirects are applied"
        ),
        Some(RefusedSource::Rewrite(source)) => format!(
            "{source} is not a source Vercel's routing reads, so, as on Vercel, none of its redirects with status 200 \
             (rewrites) are applied; the others are"
        ),
    };
    spec.warn("gatsby-node", "createRedirect", &note);
    Ok(())
}
