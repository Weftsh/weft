use super::{knows, shape};
use crate::only_tests_build::TestFiles;
use crate::scan::repo_files;
use crate::unnamed_files::modules;

const LIB: &str = "crates/adapters/s3/src/lib.rs";

/// What is said of `file` when the crate's root holds `named`.
fn said(file: &str, named: &str) -> Vec<String> {
    let tests = TestFiles::among(&[(LIB, modules(named)), (file, Vec::new())]);
    shape(&[LIB.to_owned(), file.to_owned()], &tests)
}

/// Each kind of name the rules leave out, and the `mod` that names it.
const NAMES: [(&str, &str); 13] = [
    ("crates/adapters/s3/src/web_tests.rs", "mod web_tests;\n"),
    ("crates/adapters/s3/src/tests.rs", "mod tests;\n"),
    ("crates/adapters/s3/src/webtests.rs", "mod webtests;\n"),
    ("crates/adapters/s3/src/tests_waiting.rs", "mod tests_waiting;\n"),
    ("crates/adapters/s3/src/tests/waiting.rs", "#[path = \"tests/waiting.rs\"]\nmod waiting;\n"),
    ("crates/adapters/s3/src/web/tests/mod.rs", "#[path = \"web/tests/mod.rs\"]\nmod web;\n"),
    ("crates/adapters/s3/src/tests/web/deep.rs", "#[path = \"tests/web/deep.rs\"]\nmod deep;\n"),
    // The `*` of `**/tests*.rs` takes a `/` too, so a folder whose name only starts so is left out whole.
    ("crates/adapters/s3/src/testsupport/waiting.rs", "#[path = \"testsupport/waiting.rs\"]\nmod waiting;\n"),
    ("crates/adapters/s3/src/tests_support/mod.rs", "mod tests_support;\n"),
    ("crates/adapters/s3/src/web/tests_support/a.rs", "#[path = \"web/tests_support/a.rs\"]\nmod a;\n"),
    ("crates/adapters/s3/src/stand_in.rs", "mod stand_in;\n"),
    ("crates/adapters/s3/src/stand_in_server.rs", "mod stand_in_server;\n"),
    ("crates/adapters/s3/src/stand_ins/one.rs", "#[path = \"stand_ins/one.rs\"]\nmod one;\n"),
];

#[test]
fn refuses_a_file_that_ships_under_a_tests_name() {
    for (file, named) in NAMES {
        for named in [named.to_owned(), format!("#[cfg(any(test, unix))]\n{named}"), format!("pub {named}")] {
            let said = said(file, &named);
            assert_eq!(said.len(), 1, "{file}: {named}");
            assert!(said[0].starts_with(&format!("{file}: ")), "{}", said[0]);
            assert!(
                said[0].contains("rename it") && said[0].contains("only under `#[cfg(test)]`"),
                "{}",
                said[0]
            );
        }
    }
}

#[test]
fn refuses_what_ships_in_a_crate_whose_folder_has_such_a_name() {
    assert_eq!(said("crates/testsuite/src/lib.rs", "").len(), 1);
}

/// The two of xtask as they were on 58b424d5, which the pack's rules passed over.
#[test]
fn refuses_the_two_that_shipped() {
    const MAIN: &str = "xtask/src/main.rs";
    let two = ["xtask/src/rust_tests.rs", "xtask/src/web_tests.rs"];
    let named = modules("mod rule_pack;\nmod rust_tests;\nmod scan;\nmod web_rules;\nmod web_tests;\n");
    let tests = TestFiles::among(&[(MAIN, named), (two[0], Vec::new()), (two[1], Vec::new())]);
    assert_eq!(shape(&two.map(str::to_owned), &tests).len(), 2);
}

#[test]
fn passes_the_same_file_named_for_tests_alone() {
    for (file, named) in NAMES {
        assert_eq!(said(file, &format!("#[cfg(test)]\n{named}")), Vec::<String>::new(), "{file}");
    }
}

#[test]
fn passes_what_ships_under_another_name_and_what_is_no_crates() {
    for (file, named) in [
        ("crates/adapters/s3/src/test_files.rs", "mod test_files;\n"),
        ("crates/adapters/s3/src/web_tests_run.rs", "mod web_tests_run;\n"),
        ("crates/adapters/s3/src/attests/one.rs", "#[path = \"attests/one.rs\"]\nmod one;\n"),
        // Cargo finds a crate's own `tests/` itself, and builds it for tests alone.
        ("crates/adapters/s3/tests/real.rs", ""),
        ("crates/adapters/s3/tests/src/real_tests.rs", ""),
        ("crates/adapters/s3/src/understand_in.rs", "mod understand_in;\n"),
        (".semgrep/web_tests.rs", ""),
        ("crates/adapters/s3/src/tests.sql", ""),
    ] {
        assert_eq!(said(file, named), Vec::<String>::new(), "{file}");
    }
}

#[test]
fn knows_the_names_the_rules_leave_out_and_no_others() {
    for glob in [
        "**/*_tests.rs",
        "**/tests.rs",
        "**/tests*.rs",
        "**/tests_*.rs",
        "**/tests/**",
        "**/stand_in*.rs",
        "crates/adapters/**/stand_in_*.rs",
        "crates/adapters/github/src/*tests.rs",
        "crates/**/tests/**",
        "crates/**/stand_in.rs",
        // Places, and files named whole.
        "crates/fuzz/**",
        "crates/application/src/testing/**",
        "crates/adapters/*/src/**/*.rs",
        "**/*.rs",
        "crates/adapters/buildah/src/testing.rs",
    ] {
        assert!(knows(glob), "{glob}");
    }
    for glob in [
        "**/*_test.rs",
        "**/fake*.rs",
        "**/support.rs",
        "**/fixtures/**",
        "bins/router/src/*_cases.rs",
        // The name in the middle, last, and after a `*` in its own part (#2534).
        "crates/**/testing/**",
        "crates/*/testing/**",
        "crates/**/testing.rs",
        "crates/*testing/**",
    ] {
        assert!(!knows(glob), "{glob}");
    }
}

#[test]
fn finds_none_in_this_repository() {
    let root = crate::own_tree::whole();
    let files = repo_files(root).unwrap();
    assert_eq!(shape(&files, &TestFiles::of(root, &files).unwrap()), Vec::<String>::new());
}
