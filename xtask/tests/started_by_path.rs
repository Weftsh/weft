//! `target/debug/xtask` started as a person starts it, without cargo: nothing says which tree it runs in but its folder.
#![cfg(test)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The program's own tree: the folder that holds `xtask/`.
fn own_tree() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn empty_folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-xtask-by-path-{name}-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `xtask map` only reads, and prints the map of the tree it was built in.
fn map_in(folder: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("map")
        .current_dir(folder)
        .env_remove("CARGO_MANIFEST_DIR")
        .output()
        .unwrap()
}

fn runs_in(folder: &Path) {
    let ran = map_in(folder);
    assert!(ran.status.success(), "{}: {}", folder.display(), String::from_utf8_lossy(&ran.stderr));
    assert!(String::from_utf8_lossy(&ran.stdout).contains("`xtask`"));
}

#[test]
fn another_tree_is_refused_from_its_root_and_from_a_folder_below() {
    let tree = empty_folder("other").canonicalize().unwrap();
    let below = tree.join("crates/domain");
    for folder in [&below, &tree.join("xtask")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(tree.join("xtask/Cargo.toml"), "").unwrap();
    for folder in [&tree, &below] {
        let refused = map_in(folder);
        let said = String::from_utf8_lossy(&refused.stderr);
        assert_eq!(refused.status.code(), Some(1), "in {}: {said}", folder.display());
        assert!(refused.stdout.is_empty(), "it went on");
        for says in [
            &format!("built in {},", own_tree().display()),
            &format!("run in {}:", tree.display()),
            "`cargo build -p xtask`",
        ] {
            assert!(said.contains(says), "no {says:?} in: {said}");
        }
    }
    std::fs::remove_dir_all(&tree).unwrap();
}

#[test]
fn a_folder_below_its_own_tree_runs() {
    runs_in(&own_tree().join("crates/domain"));
    runs_in(&own_tree().join("xtask"));
}

#[test]
fn its_own_tree_reached_through_a_link_runs() {
    let dir = empty_folder("link");
    std::os::unix::fs::symlink(own_tree(), dir.join("link")).unwrap();
    runs_in(&dir.join("link"));
    runs_in(&dir.join("link/crates/domain"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn outside_any_tree_it_runs() {
    let dir = empty_folder("outside");
    runs_in(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
}
