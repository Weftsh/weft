//! The X pixel a project's variable asks for (decision 2578), put into a build's pages by the agent once the
//! build has run: the putting itself is `weft_os::pixel`'s, shared with the step a workflow runs over a site
//! it built, and this module is what of a build it goes into and what the build's log says of it. The ID is a
//! public name once a page carries it, but the log is told counts only, never the ID.

use std::path::{Path, PathBuf};

use weft_domain::{DeploySpec, Serves};

/// The variable that asks for the pixel, and whose value is the pixel's ID at X. Like every variable, it is
/// the build's for the environment it was set for (decision 0200): a preview carries it only where it was
/// set for previews.
pub(crate) const VARIABLE: &str = "WEFT_X_PIXEL_ID";

/// Puts the pixel `id` names into the pages the build of `spec` in the project's folder `dir` serves, and
/// says what was done through `say`, the build's log. An empty value asks for nothing, as an unset variable
/// does. A value that is not an ID X gives fails the build, rather than put a broken snippet in every page.
pub(crate) fn put(spec: &DeploySpec, dir: &Path, id: &str, say: &dyn Fn(&str)) -> Result<(), String> {
    if id.trim().is_empty() {
        return Ok(());
    }
    if !weft_os::pixel::is_id(id) {
        return Err(format!(
            "{VARIABLE} is not a pixel ID X gives (letters, digits, - and _), so no pixel was put in the \
             build's pages"
        ));
    }
    let mut total = weft_os::pixel::Put::default();
    for folder in folders(spec, dir) {
        let put = weft_os::pixel::inject(&folder, id, &weft_domain::never_served)
            .map_err(|e| format!("could not put the X pixel in the build's pages: {e}"))?;
        total.added += put.added;
        total.already += put.already;
        total.no_head += put.no_head;
    }
    if total.added + total.already + total.no_head > 0 {
        say(&format!(
            "weft: the X pixel is in {} of the build's pages ({} already carried it, {} have no </head> and \
             were left as they were)",
            total.added, total.already, total.no_head
        ));
    }
    Ok(())
}

/// The folders of the project's folder `dir` a build of `spec` serves pages from, as the router reads the
/// same spec (its `serves`): the output folder the build names, or the project's folder itself for a site
/// that is only files. None for a deploy whose pages a process renders as they are asked for, or that
/// serves nothing: there is no page on disk to put the pixel in, and a Dockerfile build's pages are inside
/// its image, where the Dockerfile itself can put what it likes.
fn folders(spec: &DeploySpec, dir: &Path) -> Vec<PathBuf> {
    match spec.serves() {
        Serves::Output(folder) => vec![dir.join(folder)],
        Serves::Checkout | Serves::CheckoutWithFunctions => vec![dir.to_path_buf()],
        Serves::App | Serves::Nothing => Vec::new(),
    }
}

#[cfg(test)]
#[path = "pixel_tests.rs"]
mod tests;
