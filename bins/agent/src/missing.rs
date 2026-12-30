//! What the agent tells the control plane it lacks (decision 0036): the routed revisions it has no build for,
//! which are built again here, and the id of its data folder, made with the folder, so a server whose folder
//! is lost and made anew is answered anew.

use std::collections::BTreeSet;
use std::path::Path;

use weft_contracts::{MissingBuild, RouteMove, RoutingTable};
use weft_domain::{ProjectId, RevisionId};
use weft_ports::Ids;

use crate::kept_file::read_if_there;

/// The most missing builds told at once: the control plane takes as many in a turn.
const MOST: usize = weft_application::rebuilds::MOST_AT_ONCE;

/// The data folder's id, made the first time and kept in the folder; none if it cannot be written there. None too if it
/// is there and cannot be read: a new one would say that the folder was lost.
pub(crate) fn folder_id(data_dir: &Path) -> Option<String> {
    let path = data_dir.join("folder-id");
    let held = match read_if_there(&path) {
        Ok(held) => held,
        Err(error) => {
            tracing::error!(path = %path.display(), %error, "cannot read the id of this server's data folder");
            return None;
        }
    };
    if let Some(id) = held.and_then(|held| String::from_utf8(held).ok()) {
        return Some(id.trim().to_owned()).filter(|id| !id.is_empty());
    }
    let id = weft_adapter_system::RandomIds.next("folder");
    std::fs::create_dir_all(data_dir).and_then(|()| std::fs::write(&path, &id)).ok()?;
    Some(id)
}

/// The revisions `table` routes here that have no build in `data_dir`: not one whose app moved off this server,
/// whose requests the router sends on to where it runs now (decision 0071).
pub(crate) fn missing(data_dir: &Path, table: &RoutingTable) -> Vec<MissingBuild> {
    let routed: BTreeSet<(&str, &str)> = table
        .every_route()
        .filter(|r| !matches!(r.moving, Some(RouteMove::Forwarding { .. })))
        .map(|r| (r.project.as_str(), r.revision.as_str()))
        .collect();
    routed
        .into_iter()
        // Ids from the control plane, checked before they become a path.
        .filter(|(project, revision)| {
            ProjectId::parse(project).is_ok() && RevisionId::parse(revision).is_ok()
        })
        .filter(|(project, revision)| !crate::unbuilt::has_build(data_dir, project, revision))
        .take(MOST)
        .map(|(project, revision)| MissingBuild { project: project.into(), revision: revision.into() })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use weft_testkit::TempDir;

    use super::*;
    use crate::kept_file::tests::unreadable;

    #[test]
    fn keeps_one_id_for_a_folder_and_makes_a_new_one_for_a_new_folder() {
        let (first, second) = (TempDir::new("agent-folder-a"), TempDir::new("agent-folder-b"));
        let id = folder_id(first.path()).unwrap();
        assert_eq!(folder_id(first.path()), Some(id.clone()), "the same folder keeps its id");
        assert_ne!(folder_id(second.path()), Some(id), "a new folder is a new id");
    }

    #[test]
    fn a_folder_whose_id_cannot_be_read_has_none_and_the_file_is_left_as_it_is() {
        let data = TempDir::new("agent-folder-unread");
        let path = data.path().join("folder-id");
        unreadable(&path);
        assert_eq!(folder_id(data.path()), None, "a new id would say that the folder was lost");
        assert_eq!(std::fs::read_link(&path).unwrap(), path);

        // One that could be written over all the same. Root reads it, and is answered what it holds.
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, "folder_1").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o200)).unwrap();
        let id = folder_id(data.path());
        assert!(matches!(id.as_deref(), None | Some("folder_1")), "{id:?}");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "folder_1");
    }

    #[test]
    fn names_the_routed_revisions_with_no_build_here() {
        let data = TempDir::new("agent-missing");
        let routes = serde_json::json!({"routes": [
            {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"},
            {"host": "www.shop.test", "project": "prj_1", "revision": "rev_1", "environment": "production"},
            {"host": "blog.weft.test", "project": "prj_2", "revision": "rev_2", "environment": "production"},
            {"host": "x.weft.test", "project": "../etc", "revision": "rev_3", "environment": "production"},
            {"host": "docs.example", "project": "prj_3", "revision": "rev_4", "environment": "production",
             "moving": {"part": "forwarding", "id": "mov_1", "to": "203.0.113.2"}}
        ]});
        let table: RoutingTable = serde_json::from_value(routes).unwrap();
        let built = data.path().join("builds/prj_2");
        std::fs::create_dir_all(&built).unwrap();
        std::fs::write(built.join("rev_2.deploy.json"), "{}").unwrap();
        let wanted = MissingBuild { project: "prj_1".into(), revision: "rev_1".into() };
        assert_eq!(missing(data.path(), &table), [wanted]);
    }
}
