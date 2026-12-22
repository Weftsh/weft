//! What a build's hook needs (decision 0147), put in the project's folder before its commands run. For Gatsby: Weft's
//! hook and what renders its pages, in `.weft`, and gatsby-node wrapped so its own `onPostBuild` runs and then the
//! hook's, as Vercel's static-build wraps it for its builder plugin. Each is written within the build through no link,
//! as the hosts are: a repository can leave `.weft`, or a folder on the way to the project, as a link to anywhere on the
//! server, and nothing is written there. gatsby-node itself may be a link, which is moved as itself.

use std::path::Path;

use weft_adapter_frameworks::{
    GATSBY_HOOK, GATSBY_HOOK_SCRIPT, GATSBY_NODE_FILES, GATSBY_SSR, GATSBY_SSR_SCRIPT, gatsby_node,
};
use weft_domain::BuildHook;
use weft_folders::Folder;

/// Puts `hook`'s files in place in `dir`, the project's folder in `workdir`, the agent's own.
pub(crate) fn put(hook: BuildHook, workdir: &Path, dir: &Path) -> Result<(), String> {
    match hook {
        BuildHook::Gatsby => {
            gatsby(workdir, dir).map_err(|e| format!("could not put Gatsby's build hook in place: {e}"))
        }
    }
}

fn gatsby(workdir: &Path, dir: &Path) -> std::io::Result<()> {
    // The agent's own folder may be reached through a link of the operator's; nothing in the build may.
    let base = Folder::open(&std::fs::canonicalize(workdir)?)?;
    let root = dir.strip_prefix(workdir).ok().and_then(Path::to_str).unwrap_or_default();
    let root = if root.is_empty() { String::new() } else { format!("{root}/") };
    let within = |path: &str| format!("{root}{path}");
    base.write(&within(GATSBY_HOOK), GATSBY_HOOK_SCRIPT.as_bytes(), None)?;
    base.write(&within(GATSBY_SSR), GATSBY_SSR_SCRIPT.as_bytes(), None)?;
    let existing =
        GATSBY_NODE_FILES.into_iter().find(|file| std::fs::symlink_metadata(dir.join(file)).is_ok());
    let wrapped = gatsby_node(existing);
    if let Some((from, to)) = &wrapped.moved
        && std::fs::symlink_metadata(dir.join(to)).is_err()
    {
        base.rename(&within(from), &within(to))?;
    }
    base.write(&within(&wrapped.file), wrapped.contents.as_bytes(), None)
}

#[cfg(test)]
#[path = "build_hooks_tests.rs"]
mod tests;
