use std::path::PathBuf;

use super::*;

/// A folder with `files` in it and rustfmt's settings as they are here.
fn folder(label: &str, files: &[(&str, &str)]) -> (PathBuf, Vec<String>) {
    let dir = std::env::temp_dir().join(format!("weft-layout-{}-{label}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    for (file, text) in files.iter().chain([&("rustfmt.toml", include_str!("../../rustfmt.toml"))]) {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    (dir, files.iter().map(|(file, _)| (*file).to_owned()).collect())
}

/// Two ways to write one line, the second as rustfmt has it.
const OTHERWISE: &str = "fn one() { let _ =  1; }\n";
const AS_IT_SHOULD: &str = "fn one() {\n    let _ = 1;\n}\n";

#[test]
fn names_a_file_that_no_module_names_and_how_to_repair_it() {
    let files = [
        ("src/lib.rs", "mod named;\n"),
        ("src/named.rs", AS_IT_SHOULD),
        ("src/checks/found_by_the_build.rs", OTHERWISE),
    ];
    let (dir, files) = folder("unnamed", &files);
    let said = problem(&dir, &files).unwrap();
    assert!(said.contains("1 Rust file(s)"), "{said}");
    assert!(said.contains("`rustfmt src/checks/found_by_the_build.rs`"), "{said}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// The lines of `factory_check_paths_tests.rs` in #927 as they were pushed (`dba9c6ea`), and as `lint` asked for them.
#[test]
fn names_the_file_that_lint_refused_after_a_green_check() {
    let pushed = r#"fn the_same_table(table: [(&str, bool); 2]) {
    for (line, sound) in table {
        let (printed, ok) = check(&Said { name: "line", comments, files: vec![file("CLAUDE.md")], ..Said::default() });
    }
}
"#;
    let repaired = pushed.replace(" = check(&Said", " =\n            check(&Said");
    let file = "xtask/src/factory_check_paths_tests.rs";
    let (dir, files) = folder("pushed", &[(file, pushed)]);
    let said = problem(&dir, &files).unwrap();
    assert!(said.contains(&format!("`rustfmt {file}`")), "{said}");
    std::fs::write(dir.join(file), repaired).unwrap();
    assert_eq!(problem(&dir, &files), None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn names_a_file_once_though_another_names_it_as_its_module() {
    let (dir, files) = folder("named", &[("src/lib.rs", "mod named;\n"), ("src/named.rs", OTHERWISE)]);
    let said = problem(&dir, &files).unwrap();
    assert!(said.contains("1 Rust file(s)") && said.contains("`rustfmt src/named.rs`"), "{said}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn has_nothing_to_say_of_files_laid_out_right_a_deleted_one_or_semgreps_fixtures() {
    let (dir, mut files) = folder(
        "right",
        &[("src/lib.rs", AS_IT_SHOULD), (".semgrep/a-rule.rs", OTHERWISE), ("notes.md", "x")],
    );
    files.push("src/deleted.rs".to_owned());
    assert_eq!(problem(&dir, &files), None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn says_that_a_file_could_not_be_read_and_does_not_pass_it() {
    let (dir, files) = folder("broken", &[("src/lib.rs", "fn one( {\n")]);
    let said = problem(&dir, &files).unwrap();
    assert!(said.starts_with("rustfmt could not read every file") && said.contains("src/lib.rs"), "{said}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Handed every file at once, rustfmt read most of the tree three times: 12.9 s of a processor for 4.8.
#[test]
fn says_which_modules_it_read_so_that_none_is_handed_to_it_again() {
    let (dir, _) = folder("read", &[("src/lib.rs", "mod named;\n"), ("src/named.rs", OTHERWISE)]);
    let mut looked = looked(&dir, &[&"src/lib.rs".to_owned()]).unwrap();
    looked.read.sort();
    assert_eq!(looked.read, ["src/lib.rs", "src/named.rs"]);
    assert_eq!(looked.otherwise, ["src/named.rs"]);
    std::fs::remove_dir_all(dir).unwrap();
}
