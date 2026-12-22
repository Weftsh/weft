//! Where in what a build fetched the project lives: its root directory.

use std::path::PathBuf;

use weft_domain::RootDirectory;

use crate::server_build::BuildRequest;

/// Refuses a root directory kept in words this release cannot read (`RootDirectory::unreadable`), before anything is
/// fetched. A clone would be found not to hold it, but a folder someone uploaded is put in the root it does not hold,
/// and would be built whole in its place.
pub(crate) fn known(root: Option<&RootDirectory>) -> Result<(), String> {
    match root.filter(|root| root.is_unreadable()) {
        None => Ok(()),
        Some(root) => Err(format!(
            "the project's root directory {root} is kept in words this release of Weft does not know: set it again, \
             in the project's settings or with `weft projects update --root-directory`"
        )),
    }
}

/// The project's directory in the work directory, once the code is there.
pub(crate) fn found(request: &BuildRequest<'_>) -> Result<PathBuf, String> {
    let Some(root) = request.root else { return Ok(request.workdir.to_path_buf()) };
    let dir = request.workdir.join(root.as_str());
    if dir.is_dir() {
        Ok(dir)
    } else {
        Err(format!("the root directory {root} is not in the repository on {}", request.branch))
    }
}
