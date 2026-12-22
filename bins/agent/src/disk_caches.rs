//! What the router keeps for each revision beside its build, as the disk runs short (decision 0185): the answers of a
//! build output's prerendered functions (`<data>/page-cache/<project>/<revision>`, decision 0148) and the images it
//! made and fetched (`<data>/image-cache/...`, decisions 0022 and 0026). Every deploy starts new ones, so those of
//! revisions no longer here would add up until an app that wrote little was stopped for them. All of it is made again as
//! visitors ask for it, so it goes before any build does, and each build takes its own with it.
//!
//! The router may still be writing in a folder whose revision was just let go of. It writes each file whole, beside its
//! place, so it finds the folder gone and answers without keeping, or makes the folder again, which the next look
//! removes.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use weft_contracts::Upstreams;

use crate::Agent;

/// The folders of the data folder the router keeps them in, each `<project>/<revision>` below.
const KEPT: [&str; 2] = ["page-cache", "image-cache"];

impl Agent {
    /// Removes what the router keeps for revisions the last routing table does not name and no process here runs, the
    /// longest unwritten first, until the disk is above its floor. Whether it removed any.
    pub(crate) fn free_caches(&self) -> bool {
        let Some(in_use) = self.in_use() else { return false };
        let mut removed = false;
        for (_, key, folder) in caches(&self.config.data_dir) {
            if in_use.contains(&key) {
                continue;
            }
            if self.floor.refusal().is_none() {
                break;
            }
            match weft_folders::remove(&folder) {
                Ok(()) => {
                    removed = true;
                    let shown = folder.display();
                    eprintln!(
                        "the disk is nearly full: removed {shown}, kept for a revision nothing here runs"
                    );
                }
                Err(error) => eprintln!("could not remove {} to free the disk: {error}", folder.display()),
            }
        }
        removed
    }
}

/// Removes what the router keeps for `project`'s `revision`, whose build goes.
pub(crate) fn remove(data_dir: &Path, project: &str, revision: &str) -> std::io::Result<()> {
    KEPT.iter().try_for_each(|kept| weft_folders::remove(&data_dir.join(kept).join(project).join(revision)))
}

/// Every revision's folder the router keeps something in, the longest unwritten first, as
/// `(when, <project>/<revision>, folder)`.
fn caches(data_dir: &Path) -> Vec<(SystemTime, String, PathBuf)> {
    let folders = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut found = Vec::new();
    for project in KEPT.iter().flat_map(|kept| folders(&data_dir.join(kept))) {
        for revision in folders(&project.path()) {
            let (Ok(meta), Some(project), Some(name)) = (
                revision.metadata(),
                project.file_name().to_str().map(str::to_owned),
                revision.file_name().into_string().ok(),
            ) else {
                continue;
            };
            let written = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            found.push((written, Upstreams::key(&project, &name), revision.path()));
        }
    }
    found.sort();
    found
}
