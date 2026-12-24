use super::{READERS, problems};
use crate::scan::{Strings, at_the_edges, misled};

#[path = "unnamed_files_e75f9796_tests.rs"]
mod as_it_was;

const AS_IT_WAS: &str = include_str!("unnamed_files_e75f9796_tests.rs");
const CHECK: &str = "xtask/src/unnamed_files.rs";
const TESTS: &str = "xtask/src/unnamed_files_tests.rs";
const NAMED: &str = "#[cfg(test)]\n#[path = \"unnamed_files_tests.rs\"]\nmod tests;\n";
const ASKING: &str = "#[test]\nfn hard() {\n    at_the_edges(BAD, Strings::Skipped, seen);\n}\n";

fn found_with(not_asked: &[(&str, &str)], tree: &[(&str, &str)]) -> Vec<String> {
    let files: Vec<String> = tree.iter().map(|(file, _)| (*file).to_owned()).collect();
    let read = |file: &str| Some(tree.iter().find(|(there, _)| *there == file)?.1.to_owned());
    problems(&files, not_asked, read)
}

fn found(tree: &[(&str, &str)]) -> Vec<String> {
    found_with(&[], tree)
}

/// #722 as it was first sent: its tests asked about comments, and about no string.
#[test]
fn refuses_unnamed_files_as_it_was_and_it_fails_the_hard_cases() {
    let check = format!("{AS_IT_WAS}\n{NAMED}");
    let tests = "#[test]\nfn a_mod_in_a_comment_names_nothing() {}\n";
    let refused = found(&[(CHECK, &check), (TESTS, tests)]);
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert!(refused[0].starts_with(&format!("{CHECK}: ")), "{refused:?}");
    assert!(refused[0].contains("call `crate::scan::at_the_edges`"), "{refused:?}");
    assert!(found(&[(CHECK, &check), (TESTS, &format!("{tests}{ASKING}"))]).is_empty());

    let bad = "#[path = \"promo_tests.rs\"]\nmod promo;";
    let wrong = misled(bad, Strings::Skipped, |text| {
        as_it_was::modules(text)
            .iter()
            .any(|module| module.name == "promo" && module.path.as_deref() == Some("promo_tests.rs"))
    });
    assert_eq!(
        wrong,
        [
            "found in a string after \"const F: &str = r##\\\"\\n\"",
            "found in a string after \"const F: &[u8] = br##\\\"\\n\"",
        ]
    );
}

#[test]
fn refuses_each_reader_until_the_checks_own_tests_ask() {
    for reader in READERS {
        let check = format!("use crate::scan::{reader};\nfn read(text: &str) {{ {reader}(text); }}\n");
        let refused = found(&[("xtask/src/security/a.rs", &check)]);
        assert!(refused.len() == 1 && refused[0].contains(&format!("`{reader}`")), "{refused:?}");
        let inline = format!("{check}#[cfg(test)]\nmod tests {{\n{ASKING}}}\n");
        assert!(found(&[("xtask/src/security/a.rs", &inline)]).is_empty());
        let beside = format!("{check}#[cfg(test)]\n#[path = \"a_tests.rs\"]\nmod tests;\n");
        let tree = [("xtask/src/security/a.rs", beside.as_str()), ("xtask/src/security/a_tests.rs", ASKING)];
        assert!(found(&tree).is_empty());
        for not in [
            "// at_the_edges(BAD, Strings::Skipped, seen);\n",
            "const A: &str = \"at_the_edges(\";\n",
            "use crate::scan::at_the_edges;\n",
            "#[test]\nfn cuts_at_the_edges() {}\n",
            "#[test]\nfn at_the_edges() {}\n",
        ] {
            let tree = [("xtask/src/security/a.rs", beside.as_str()), ("xtask/src/security/a_tests.rs", not)];
            assert_eq!(found(&tree).len(), 1, "{not}");
        }
        // Another module's tests are not its own.
        let other = format!("#[path = \"a_tests.rs\"]\nmod part;\n{check}");
        let tree = [("xtask/src/security/a.rs", other.as_str()), ("xtask/src/security/a_tests.rs", ASKING)];
        assert_eq!(found(&tree).len(), 1);
    }
}

/// Where a file's tests stand says nothing of what is below them: `site_cli.rs` has a test item above its code.
#[test]
fn sees_a_reader_below_any_test_item() {
    let uses = "fn read(text: &str) -> String {\n    blank_literals(text)\n}\n";
    let file = "xtask/src/a.rs";
    let beside = "#[cfg(test)]\n#[path = \"a_tests.rs\"]\nmod tests;\n";
    for item in [
        beside,
        "#[cfg(test)]\nmod tests; // why it is here\n",
        "#[cfg(test)]\nmod early {}\n",
        "#[cfg(test)] mod early {}\n",
        "#[cfg(test)]\npub(super) use part::{a, b};\n",
        "#[cfg(test)]\nfn early() {\n    let brace = \"{\";\n}\n",
        "#[cfg(test)]\nfn early<T, U>(\n    a: T,\n    b: U,\n) -> Vec<T>\nwhere\n    T: From<U>,\n{\n}\n",
        "#[cfg(test)]\nconst EARLY: &str = r#\"\n#[cfg(test)]\nfn a() {\n\"#;\n",
    ] {
        let refused = found(&[(file, &format!("{item}{uses}"))]);
        assert!(refused.len() == 1 && refused[0].contains("`blank_literals`"), "{item}{refused:?}");
    }
    // Declared above the code, its tests are still its own.
    let check = format!("{beside}{uses}");
    assert!(found(&[(file, &check), ("xtask/src/a_tests.rs", ASKING)]).is_empty());
    // A module that ships is not one of its tests for standing below them.
    let part = format!("{uses}#[cfg(test)]\nmod early {{}}\n#[path = \"part.rs\"]\nmod part;\n");
    assert_eq!(found(&[(file, &part), ("xtask/src/part.rs", ASKING)]).len(), 1);
}

#[test]
fn leaves_out_the_readers_the_tests_and_what_reads_no_rust() {
    let uses = "fn read(text: &str) { blank_literals(text); }\n";
    for file in ["xtask/src/scan.rs", "xtask/src/scan_rust.rs", "xtask/src/a_tests.rs", "crates/a/src/lib.rs"]
    {
        assert!(found(&[(file, uses)]).is_empty(), "{file}");
    }
    let in_tests = format!("fn a() {{}}\n#[cfg(test)]\nmod tests {{\n{uses}}}\n");
    assert!(found(&[("xtask/src/a.rs", &in_tests)]).is_empty());
}

#[test]
fn the_list_of_those_not_asked_only_gets_shorter() {
    let file = "xtask/src/a.rs";
    let listed = [(file, "a reason")];
    let uses = "fn read(text: &str) { blank_literals(text); }\n";
    assert!(found_with(&listed, &[(file, uses)]).is_empty());
    let asked = format!("{uses}#[cfg(test)]\nmod tests {{\n{ASKING}}}\n");
    for tree in [vec![(file, asked.as_str())], vec![(file, "fn a() {}\n")], vec![]] {
        let refused = found_with(&listed, &tree);
        assert!(refused.len() == 1 && refused[0].contains("take it off the list"), "{refused:?}");
    }
}

#[test]
fn is_asked_the_hard_cases_itself() {
    at_the_edges("fn read(text: &str) { blank_literals(text); }", Strings::Skipped, |text| {
        !found(&[("xtask/src/a.rs", text)]).is_empty()
    });
    // What asks is code too: a call in a comment or a string asks nothing.
    at_the_edges(ASKING, Strings::Skipped, |text| {
        let check = format!("fn read(text: &str) {{ blank_literals(text); }}\n{NAMED}");
        found(&[(CHECK, &check), (TESTS, text)]).is_empty()
    });
}
