use std::os::unix::fs::{PermissionsExt, symlink};

use weft_testkit::{TempDir, deep_tree};

use super::*;
use crate::folder::tests::DEEP;

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn removes_a_tree_whose_folders_its_owner_may_not_list_or_change() {
    // Root lists and changes any folder: this proves itself where the tests run as a user, as on CI.
    let dir = TempDir::new("folders-closed");
    let tree = dir.path().join("tree");
    for (folder, mode) in
        [("unlistable", 0o300), ("read-only", 0o555), ("impassable", 0o600), ("closed", 0o000)]
    {
        let deeper = tree.join(folder).join("deeper");
        std::fs::create_dir_all(&deeper).unwrap();
        std::fs::write(deeper.join("file"), "x").unwrap();
        set_mode(&deeper, mode);
        set_mode(&tree.join(folder), mode);
    }
    remove(&tree).unwrap();
    assert!(std::fs::symlink_metadata(&tree).is_err(), "the tree is gone");
    remove(&tree).unwrap();
    remove(&tree.join("in/what/is/gone")).unwrap();
}

#[test]
fn removes_a_file_or_a_link_as_itself_and_nothing_a_link_leads_to() {
    let dir = TempDir::new("folders-links");
    let (tree, outside) = (dir.path().join("tree"), dir.path().join("outside"));
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("kept"), "kept").unwrap();
    std::fs::create_dir_all(tree.join("in")).unwrap();
    symlink(&outside, tree.join("in/out")).unwrap();
    symlink(&outside, dir.path().join("link")).unwrap();
    std::fs::write(dir.path().join("file"), "x").unwrap();
    for gone in ["tree", "link", "file"] {
        remove(&dir.path().join(gone)).unwrap();
        assert!(std::fs::symlink_metadata(dir.path().join(gone)).is_err(), "{gone}");
    }
    assert_eq!(std::fs::read_to_string(outside.join("kept")).unwrap(), "kept");
}

/// An app can make folders in folders until its disk is full. Here, more of them than a path may be long, than a
/// process may have files open, and than a small thread's stack has room for.
#[test]
fn removes_a_tree_however_deep_it_is() {
    let dir = TempDir::new("folders-deep");
    let tree = dir.path().join("tree");
    deep_tree(&tree, DEEP);
    let removing = tree.clone();
    let small = std::thread::Builder::new().stack_size(128 << 10);
    small.spawn(move || remove(&removing).unwrap()).unwrap().join().unwrap();
    assert!(std::fs::symlink_metadata(&tree).is_err());
}

#[test]
fn removes_more_folders_than_it_lists_at_once() {
    let dir = TempDir::new("folders-wide");
    let tree = dir.path().join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    for n in 0..AT_ONCE + 10 {
        std::fs::create_dir(tree.join(n.to_string())).unwrap();
    }
    remove(&tree).unwrap();
    assert!(std::fs::symlink_metadata(&tree).is_err());
}
