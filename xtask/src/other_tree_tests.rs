use std::path::{Path, PathBuf};

use super::refuse;

/// Two trees with an `xtask` folder each, and a symlink to the first.
fn trees(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-xtask-trees-{name}-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    for tree in ["first", "second"] {
        std::fs::create_dir_all(dir.join(tree).join("xtask")).unwrap();
    }
    std::os::unix::fs::symlink(dir.join("first"), dir.join("link")).unwrap();
    dir
}

#[test]
fn another_tree_is_refused_with_both_folders_and_every_way_out() {
    let dir = trees("other");
    let refused =
        refuse(&[&dir.join("first/xtask")], Some(&dir.join("second/xtask"))).unwrap_err().to_string();
    for says in [
        &format!("built in {},", dir.join("first").display()),
        &format!("run in {}:", dir.join("second").display()),
        "`cargo build -p xtask` in the root of the second tree",
        "every other crate too",
        "unset CARGO_TARGET_DIR",
        "`git ls-files -z | xargs -0 touch -c`",
        "at every switch",
    ] {
        assert!(refused.contains(says), "no {says:?} in: {refused}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two worktrees with one target folder: the crate was built again, and held the other's `src/security` all the same.
#[test]
fn a_build_script_that_last_ran_in_another_tree_is_refused() {
    let dir = trees("script");
    let (first, second) = (dir.join("first/xtask"), dir.join("second/xtask"));
    let refused = refuse(&[&second, &first], Some(&second)).unwrap_err().to_string();
    assert!(refused.contains(&format!("built in {},", dir.join("first").display())), "{refused}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_tree_that_was_moved_away_is_another_one() {
    let dir = trees("gone");
    assert!(refuse(&[&dir.join("gone/xtask")], Some(&dir.join("second/xtask"))).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_same_tree_passes_also_by_a_symlink() {
    let dir = trees("same");
    let first = dir.join("first/xtask");
    refuse(&[&first], Some(&first)).unwrap();
    refuse(&[&first], Some(&dir.join("link/xtask"))).unwrap();
    refuse(&[&dir.join("link/xtask")], Some(&first)).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn outside_any_tree_there_is_nothing_to_compare() {
    refuse(&[Path::new("/nowhere/xtask")], None).unwrap();
}
