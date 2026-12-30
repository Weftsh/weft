use super::super::{CASES, REQUIREMENTS, RULES, check as whole_check};
use crate::gates::Mode;
use crate::temp_folder::TempFolder;

/// A pack of `files`, each its path from the pack's folder and its text, with ast-grep pinned as `pin` says.
fn pack(pin: &str, files: &[(&str, &str)]) -> TempFolder {
    let root = TempFolder::new("rule-pack-names-test");
    for folder in [RULES, CASES] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    std::fs::write(root.join(REQUIREMENTS), pin).unwrap();
    for (file, text) in files {
        let file = root.join(".unslop/ast-grep").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    root
}

/// What `cargo xtask check` says of a pack of `files`: these looks come before ast-grep is started.
fn refused(files: &[(&str, &str)]) -> Vec<String> {
    let said = whole_check(&pack("ast-grep-cli==0.51.3\n", files), Mode::Local).unwrap_err().to_string();
    let (first, wrong) = said.split_once('\n').unwrap_or_else(|| panic!("another look refused it: {said}"));
    assert_eq!(first, "a file of the rule pack is named for the `id` in it:");
    wrong.lines().map(|line| line.trim_start().replace(".unslop/ast-grep/", "")).collect()
}

/// `program-written-by-its-own-test` was taken for a cases file by its name (#2269).
#[test]
fn a_rule_whose_id_ends_as_a_cases_file_does_passes() {
    let files = [
        ("rules/written-by-its-own-test.yml", "id: written-by-its-own-test\n"),
        ("tests/written-by-its-own-test-test.yml", "id: 'written-by-its-own-test' # Its cases.\n"),
        ("rules/README.md", "Not read by ast-grep.\n"),
    ];
    super::check(&pack("", &files)).unwrap();
}

#[test]
fn a_file_with_another_id_than_its_name_is_refused_and_told_what_to_be_called() {
    assert_eq!(
        refused(&[("rules/a.yml", "id: b\n"), ("tests/a-test.yml", "id: b\n")]),
        [
            "rules/a.yml: its id is `b`, so call it `rules/b.yml`, or mend the id",
            "tests/a-test.yml: its id is `b`, so call it `tests/b-test.yml`, or mend the id",
        ]
    );
    assert_eq!(
        refused(&[("rules/a.yml", "id: a\n"), ("tests/a.yml", "id: a\n")]),
        ["tests/a.yml: its id is `a`, so call it `tests/a-test.yml`, or mend the id"]
    );
}

#[test]
fn a_file_with_no_id_is_named_as_having_none() {
    for none in ["language: Rust\n", "id:\n", "id: ''\n", "id: [a]\n", "rule: { id: a }\n"] {
        assert_eq!(
            refused(&[("rules/a.yml", none), ("tests/a-test.yml", "id: a\n")]),
            ["rules/a.yml: it has no `id`: give it the one it is named for"],
            "{none}"
        );
    }
}

/// ast-grep reads both, and the looks that go by a rule's name did not: such a rule needed no cases.
#[test]
fn a_file_the_other_looks_pass_over_is_refused() {
    assert_eq!(
        refused(&[
            ("rules/a.yaml", "id: a\n"),
            ("rules/more/b.yml", "id: b\n"),
            ("tests/a-test.yaml", "id: a\n"),
            ("tests/more/deep/b-test.yml", "id: b\n"),
        ]),
        [
            "rules/a.yaml: its id is `a`, so call it `rules/a.yml`, or mend the id",
            "rules/more/b.yml: its id is `b`, so call it `rules/b.yml`, or mend the id",
            "tests/a-test.yaml: its id is `a`, so call it `tests/a-test.yml`, or mend the id",
            "tests/more/deep/b-test.yml: its id is `b`, so call it `tests/b-test.yml`, or mend the id",
        ]
    );
}

#[test]
fn a_pin_that_is_no_exact_release_is_refused() {
    for release in ["0.51.*", "0.51.3rc1", "", "0..3", "+0.51.3", "0.51.3 # Why.", "0.51.3,<1"] {
        let root = pack(&format!("# Why.\nast-grep-cli=={release}\n"), &[]);
        let said = whole_check(&root, Mode::Local).unwrap_err().to_string();
        assert!(said.starts_with(&format!("{REQUIREMENTS} pins `ast-grep-cli=={release}`")), "{said}");
    }
    for none in ["ast-grep-cli>=0.51.3\n", "ast-grep-cli\n", ""] {
        let said = whole_check(&pack(none, &[]), Mode::Local).unwrap_err().to_string();
        assert!(said.starts_with(&format!("{REQUIREMENTS} pins no ")), "{said}");
    }
}

#[test]
fn a_rust_rule_that_leaves_files_out_by_a_name_that_ships_is_refused() {
    let rule = |language: &str, ignores: &str| format!("id: a\nlanguage: {language}\nignores: {ignores}\n");
    let said =
        |rule: &str| super::check(&pack("", &[("rules/a.yml", rule)])).map_err(|error| error.to_string());
    for ignores in
        ["['**/fake*.rs']", "\n  - '**/tests.rs'\n  - \"**/fake*.rs\" # Why.", "[{ glob: '**/fake*.rs' }]"]
    {
        for language in ["Rust", "rust"] {
            let said = said(&rule(language, ignores)).unwrap_err();
            assert!(said.ends_with("\n  .unslop/ast-grep/rules/a.yml: `**/fake*.rs`"), "{said}");
            assert!(said.contains("xtask/src/shipped_test_names.rs"), "{said}");
        }
    }
    said(&rule("Rust", "['**/tests*.rs', 'crates/fuzz/**']")).unwrap();
    said(&rule("TypeScript", "['**/*.test.ts']")).unwrap();
    said("id: a\nlanguage: Rust\n").unwrap();
}
