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

/// Whether an `ignores` for tests may take `file`: `*tests.rs`, `tests*.rs`, and a folder `tests` under a `src/`.
fn has_a_tests_name(file: &str) -> bool {
    let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
    name.ends_with("tests.rs")
        || name.starts_with("tests")
        || folder.split('/').skip_while(|part| *part != "src").any(|part| part == "tests")
}

#[cfg(test)]
#[path = "shipped_test_names_tests.rs"]
mod tests;
