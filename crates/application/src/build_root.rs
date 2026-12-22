//! A project's root directory as it is kept, before anything is fetched; `build_place` finds it in the checkout.

use weft_domain::RootDirectory;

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
