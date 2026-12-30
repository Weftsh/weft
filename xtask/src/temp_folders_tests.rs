use super::*;
use crate::scan::{Strings, at_the_edges, repo_files};

const FILE: &str = "xtask/src/a_check_tests.rs";
/// As the tests of the Mac's release steps had it: red in 52 of 100 runs of `cargo test` (#1238).
const BY_CASE: &str =
    r#"let dir = std::env::temp_dir().join(format!("xtask-mac-{}-{name}", std::process::id()));"#;

/// What is found in `files`, those called `_tests.rs` built by tests alone.
fn found_in(files: &[(&str, &str)], left: &[(&str, usize)]) -> Vec<String> {
    let of_tests: Vec<&str> =
        files.iter().map(|(file, _)| *file).filter(|file| file.ends_with("_tests.rs")).collect();
    found_among(files, left, &TestFiles::these(&of_tests))
}

fn found_among(files: &[(&str, &str)], left: &[(&str, usize)], tests: &TestFiles) -> Vec<String> {
    let names: Vec<String> = files.iter().map(|(file, _)| (*file).to_owned()).collect();
    problems(&names, left, tests, |file| {
        files.iter().find(|(name, _)| *name == file).map(|(_, text)| (*text).to_owned())
    })
}

#[test]
fn passes_this_repository() {
    let root = crate::own_tree::whole();
    let files = repo_files(root).unwrap();
    assert_eq!(shape(root, &files, &TestFiles::of(root, &files).unwrap()), Vec::<String>::new());
}

#[test]
fn refuses_a_folder_a_test_names_itself_however_it_asks_for_it() {
    for bad in [
        BY_CASE,
        // As the scans of the pages did, by how many files they were given.
        r#"std::env::temp_dir().join(format!("weft-web-rules-{}-{}", std::process::id(), files.len()));"#,
        // By a name with nothing but the process id beside it, and by one that is the same in every run.
        r#"let path = env::temp_dir().join(format!("weft-{label}-{}", std::process::id()));"#,
        r#"let mut dir = std::env::temp_dir(); dir.push("pictures");"#,
        "use std::env::{self, temp_dir};",
        "use std::env::{\n    current_dir,\n    temp_dir,\n};",
        "let dir = set.unwrap_or_else(std::env::temp_dir);",
    ] {
        let found = found_in(&[(FILE, bad)], &[]);
        assert_eq!(found.len(), 1, "{bad}: {found:?}");
        assert!(found[0].starts_with(FILE) && found[0].contains("temp_folder::TempFolder"), "{found:?}");
        let module = format!(
            "fn ships() {{}}\n\n#[cfg(test)]\nmod tests {{\n    {}\n}}\n",
            bad.replace('\n', "\n    ")
        );
        assert_eq!(found_in(&[("bins/cli/src/ahead.rs", &module)], &[]).len(), 1, "{module}");
    }
}

/// Both hold only test code under a name that does not say so, and `changelog_repo.rs` named its folders as #1238 did.
#[test]
fn reads_what_only_tests_build_whatever_it_is_called() {
    for file in ["xtask/src/changelog_repo.rs", "xtask/src/deploy_scripts_sandbox.rs"] {
        assert_eq!(found_among(&[(file, BY_CASE)], &[], &TestFiles::these(&[file])).len(), 1, "{file}");
        assert_eq!(found_in(&[(file, BY_CASE)], &[]), Vec::<String>::new(), "{file}, were it to ship");
    }
    // As `shake_leftovers.rs` has its tests, which need Linux's `/proc`.
    let of_linux = format!(
        "fn ships() {{}}\n\n#[cfg(all(test, target_os = \"linux\"))]\nmod tests {{\n    {BY_CASE}\n}}\n"
    );
    assert_eq!(found_in(&[("xtask/src/shake_leftovers.rs", &of_linux)], &[]).len(), 1, "{of_linux}");
}

#[test]
fn passes_the_helpers_what_ships_and_a_name_that_only_looks_alike() {
    for (file, fine) in [
        (FILE, r#"let dir = TempFolder::new("mac");"#),
        (FILE, r#"let dir = temp_dir("mac"); dir.join("gh");"#),
        (FILE, "let env = env(); own_env::temp_dirs();"),
        ("bins/cli/src/ahead.rs", "fn keep() { kept_in(&std::env::temp_dir()) }"),
        ("crates/testkit/src/temp_dir.rs", BY_CASE),
        ("tools/walk/browser.test.mjs", BY_CASE),
    ] {
        assert_eq!(found_in(&[(file, fine)], &[]), Vec::<String>::new(), "{file}: {fine}");
    }
}

#[test]
fn what_is_left_never_grows_and_goes_off_the_list_once_it_is_gone() {
    let twice = format!("{BY_CASE}\n\n{BY_CASE}");
    assert_eq!(found_in(&[(FILE, &twice)], &[(FILE, 2)]), Vec::<String>::new());
    assert_eq!(found_in(&[(FILE, BY_CASE)], &[(FILE, 2)]), Vec::<String>::new());

    let grown = found_in(&[(FILE, &twice)], &[(FILE, 1)]);
    assert!(
        matches!(grown.as_slice(), [one] if one.contains("(line 1, 3; 1 allowed in this file)")),
        "{grown:?}"
    );
    for gone in [&[(FILE, "fn a() {}")][..], &[]] {
        let stale = found_in(gone, &[(FILE, 1)]);
        assert!(
            matches!(stale.as_slice(), [one] if one.contains(FILE) && one.contains("off the list")),
            "{stale:?}"
        );
    }
}

#[test]
fn names_a_helper_the_crate_can_have() {
    let said = |file: &str| found_in(&[(file, BY_CASE)], &[]).concat();
    assert!(said("bins/agent/src/client_tests.rs").contains("weft_testkit::TempDir"));
    assert!(said("crates/ports/src/keys_tests.rs").contains("`Home`"));
}

#[test]
fn is_asked_the_hard_cases() {
    at_the_edges(BY_CASE, Strings::Skipped, |text| !asked(text, true).is_empty());
}
