//! Static checks each made for one hole a review found, so the hole cannot come back: each check has a file of its own
//! and its reason there. `cargo xtask check` runs them all through [`shape`].

use std::path::Path;

mod agent_words;
mod browser_tells;
mod filled_placeholders;
mod root_scripts;
mod signed_sums;
mod threat_model;

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = agent_words::shape(root, files);
    problems.extend(browser_tells::shape(root, files));
    problems.extend(filled_placeholders::shape(root));
    problems.extend(root_scripts::shape(root, files));
    problems.extend(signed_sums::shape(root, files));
    problems.extend(threat_model::shape(root, files));
    problems
}
