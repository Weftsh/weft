//! How a test of xtask's gets at this repository. A test that read a file which did not start it was green in the pull
//! request that broke it, and failed the next one (#364): asked for here, such a file is refused the first time the test
//! runs. `own_tree_ways.rs` refuses the ways around this.

use std::path::{Path, PathBuf};

use crate::own_tree_ways::{line_to_add, starts_the_tests};

/// The file or folder at `path`, said from this repository's root. Fails when a change to that alone would not run
/// xtask's tests, and says which line makes it do so.
#[track_caller]
pub(crate) fn file(path: &str) -> PathBuf {
    assert!(
        !path.split('/').any(|part| part == ".."),
        "{path}: say it from the repository's root, with no `..`"
    );
    let at = whole().join(path);
    // A folder is all that is below it.
    let asked = if at.is_dir() { format!("{}/", path.trim_end_matches('/')) } else { path.to_owned() };
    assert!(
        starts_the_tests(&asked),
        "a change to {asked} alone does not run xtask's tests, this one among them: {}",
        line_to_add(&asked)
    );
    at
}

/// The root of this repository, for a test of all of it. Nothing is asked, so it is for two kinds of test alone:
/// - one that runs a look `cargo xtask check` takes at every change too, such as a check's own `shape` on this repository;
/// - one that says in its comment why no change to what it reads has to start it, as
///   `finds_every_scenario_there_is_in_specs_features` does.
///
/// Any other test names what it reads, through [`file`].
pub(crate) fn whole() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

#[test]
fn gives_a_file_or_a_folder_whose_change_starts_the_tests() {
    for path in [".github/workflows/ci.yml", "Cargo.toml", "xtask/src/gates.rs"] {
        assert!(file(path).is_file(), "{path}");
    }
    for path in ["tools/walk", "tools/walk/", "xtask", ".github"] {
        assert!(file(path).is_dir(), "{path}");
    }
}

#[test]
#[should_panic(expected = r#"add `("crates/domain/src/lib.rs", "xtask"),` to `READ_BY_TESTS`"#)]
fn refuses_a_file_whose_change_starts_none_and_says_the_line_to_add() {
    file("crates/domain/src/lib.rs");
}

/// One file of it is on the list, and the rest of the folder is not.
#[test]
#[should_panic(expected = r#"add `("crates/features/src/", "xtask"),` to `READ_BY_TESTS`"#)]
fn refuses_a_folder_of_which_only_a_part_starts_them() {
    file("crates/features/src");
}

#[test]
#[should_panic(expected = "with no `..`")]
fn refuses_a_way_out_of_a_folder_that_starts_them() {
    file("xtask/../crates/domain/src/lib.rs");
}
