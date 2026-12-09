use std::os::unix::fs::{PermissionsExt, symlink};

use weft_testkit::TempDir;

use super::*;

fn mode_of(path: &Path) -> u32 {
    std::fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn removes_a_tree_whose_folders_its_owner_may_not_list_or_change() {
    // Root lists and changes any folder: this proves itself where the tests run as a user, as on CI.
    let dir = TempDir::new("agent-tree");
    let tree = dir.path().join("tree");
    for (folder, mode) in [("unlistable", 0o300), ("read-only", 0o555), ("closed", 0o000)] {
        let deeper = tree.join(folder).join("deeper");
        std::fs::create_dir_all(&deeper).unwrap();
        std::fs::write(deeper.join("file"), "x").unwrap();
        set_mode(&deeper, mode);
        set_mode(&tree.join(folder), mode);
    }
    remove(&tree).unwrap();
    assert!(std::fs::symlink_metadata(&tree).is_err(), "the tree is gone");
    assert!(remove(&tree).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound), "and says so after");
}

#[test]
fn opens_every_folder_in_a_tree_and_none_a_link_leads_to() {
    let dir = TempDir::new("agent-tree-open");
    let (tree, outside) = (dir.path().join("tree"), dir.path().join("outside"));
    std::fs::create_dir_all(tree.join("a/b")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(tree.join("a/file"), "x").unwrap();
    symlink(&outside, tree.join("a/link")).unwrap();
    for (path, mode) in [(tree.join("a/file"), 0o600), (tree.join("a/b"), 0o000), (tree.join("a"), 0o300)] {
        set_mode(&path, mode);
    }
    set_mode(&outside, 0o500);
    set_folders(&tree, 0o755);
    for folder in ["", "a", "a/b"] {
        assert_eq!(mode_of(&tree.join(folder)), 0o755, "{folder:?}");
    }
    assert_eq!(mode_of(&tree.join("a/file")), 0o600, "a file keeps its mode");
    assert_eq!(mode_of(&outside), 0o500, "a folder a link leads to is left as it was");
    set_mode(&outside, 0o755);
}
