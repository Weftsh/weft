use super::shape;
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
const NAMES: [(&str, &str); 7] = [
    ("crates/adapters/s3/src/web_tests.rs", "mod web_tests;\n"),
    ("crates/adapters/s3/src/tests.rs", "mod tests;\n"),
    ("crates/adapters/s3/src/webtests.rs", "mod webtests;\n"),
    ("crates/adapters/s3/src/tests_waiting.rs", "mod tests_waiting;\n"),
    ("crates/adapters/s3/src/tests/waiting.rs", "#[path = \"tests/waiting.rs\"]\nmod waiting;\n"),
    ("crates/adapters/s3/src/web/tests/mod.rs", "#[path = \"web/tests/mod.rs\"]\nmod web;\n"),
    ("crates/adapters/s3/src/tests/web/deep.rs", "#[path = \"tests/web/deep.rs\"]\nmod deep;\n"),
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
        (".semgrep/web_tests.rs", ""),
        ("crates/adapters/s3/src/tests.sql", ""),
    ] {
        assert_eq!(said(file, named), Vec::<String>::new(), "{file}");
    }
}

#[test]
fn finds_none_in_this_repository() {
    let root = crate::own_tree::whole();
    let files = repo_files(root).unwrap();
    assert_eq!(shape(&files, &TestFiles::of(root, &files).unwrap()), Vec::<String>::new());
}
