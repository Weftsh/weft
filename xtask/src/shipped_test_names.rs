//! Static gate: no Rust file that ships has a test's name. The rules of the Rust pack leave tests out by name in their
//! `ignores`, as ast-grep cannot ask [`TestFiles`]: they passed over two files of xtask that ship (#2478).

use crate::only_tests_build::TestFiles;

pub(crate) fn shape(files: &[String], tests: &TestFiles) -> Vec<String> {
    let named = files.iter().filter(|file| is_ours(file) && has_a_tests_name(file) && !tests.has(file));
    named
        .map(|file| {
            format!(
                "{file}: it has a test's name and is not built for tests alone, so each rule that leaves tests out by \
                 name passes over it: rename it, or name it only under `#[cfg(test)]`"
            )
        })
        .collect()
}

fn is_ours(file: &str) -> bool {
    file.ends_with(".rs") && ["bins/", "crates/", "xtask/"].iter().any(|at| file.starts_with(at))
}

/// Whether an `ignores` for tests may take `file`: `*tests.rs`, `tests*.rs`, `stand_in*.rs` and `tests/**`. A `*` of
/// ast-grep's takes a `/` too, so `**/tests*.rs` leaves out all of a folder `testsupport`.
fn has_a_tests_name(file: &str) -> bool {
    file.ends_with("tests.rs")
        || file.split('/').any(|part| part.starts_with("tests") || part.starts_with("stand_in"))
}

/// Whether the names `glob` leaves out, an entry of a Rust rule's `ignores`, are ones that no file that ships may have.
/// It leaves out by name when one stands in or after its first part with a `*`, wherever that is. One that says a place
/// (`crates/fuzz/**`) or one file leaves nothing out by its name.
pub(crate) fn knows(glob: &str) -> bool {
    let mut from_a_star = glob.split('/').skip_while(|part| !part.contains('*'));
    let by_name = from_a_star.any(|part| !["*", "**", "*.rs", "src"].contains(&part));
    !by_name || has_a_tests_name(&glob.replace("**/", "src/").replace('*', "x/y"))
}

#[cfg(test)]
#[path = "shipped_test_names_tests.rs"]
mod tests;
