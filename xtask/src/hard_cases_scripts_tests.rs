use super::{COUNTED, CUTS, ENDINGS, READERS, problems};
use crate::scan::{Strings, at_the_edges};

/// The three past mistakes, word for word (#1866).
const PAST: &str = include_str!("scan_edges_past_tests.rs");
const CHECK: &str = "xtask/src/security/a.rs";
const TESTS: &str = "xtask/src/security/a_tests.rs";
const NAMED: &str = "#[cfg(test)]\n#[path = \"a_tests.rs\"]\nmod tests;\n";
const ASKING: &str = "#[test]\nfn layouts() {\n    in_every_layout(PIECE, READ, &[], seen);\n}\n";
const SCRIPT: &str = "const READ: &str = \"web/site/tests/live.mjs\";\n";
const CALL: &str = "fn read(text: &str) { text.split(\"call(\"); }\n";

fn found_with(not_asked: &[(&str, &str)], tree: &[(&str, &str)]) -> Vec<String> {
    let files: Vec<String> = tree.iter().map(|(file, _)| (*file).to_owned()).collect();
    let read = |file: &str| Some(tree.iter().find(|(there, _)| *there == file)?.1.to_owned());
    problems(&files, not_asked, read)
}

fn found(tree: &[(&str, &str)]) -> Vec<String> {
    found_with(&[], tree)
}

/// Whether a check that names a script beside `code` is refused for `how`.
fn refused_for(code: &str, how: &str) -> bool {
    let refused = found(&[(CHECK, &format!("{SCRIPT}{code}"))]);
    refused.len() == 1 && refused[0].starts_with(&format!("{CHECK}: ")) && refused[0].contains(how)
}

/// What cuts a text by `how`, in a function of its own.
fn cutting(how: &str) -> String {
    format!("fn read(text: &str) {{\n    text{how};\n}}\n")
}

#[test]
fn refuses_the_three_past_mistakes() {
    let checks: Vec<String> =
        PAST.split("\npub(super) fn ").skip(1).map(|check| format!("pub(super) fn {check}")).collect();
    let cut_at = [("tools_asked", "`\"answersOf<\"`"), ("asked", "`'('`"), ("servers", "`'{'`")];
    assert_eq!(checks.len(), cut_at.len());
    for (check, (name, at)) in checks.iter().zip(cut_at) {
        assert!(check.starts_with(&format!("pub(super) fn {name}(")), "{check}");
        assert!(refused_for(check, &format!("cuts it at {at}")), "{name}");
        assert!(refused_for(check, "call `crate::scan::in_every_layout`"), "{name}");
        let asked = format!("{SCRIPT}{check}\n{NAMED}");
        assert!(found(&[(CHECK, &asked), (TESTS, ASKING)]).is_empty(), "{name}");
    }
}

#[test]
fn neither_half_alone_is_a_reason() {
    let seconds = cutting(".strip_prefix(\"Duration::from_secs(\")");
    for no_reason in [
        SCRIPT,
        CALL,
        "use crate::scan::strip_ts_comments;\n",
        // As `privacy_page.rs` has them side by side.
        &format!("{SCRIPT}{seconds}"),
        // What a file says of a script in a comment or in its tests is not what it reads.
        &format!("// \"live.mjs\"\n{CALL}"),
        &format!("{CALL}#[cfg(test)]\nmod tests {{\n    {SCRIPT}}}\n"),
        &format!("{SCRIPT}#[cfg(test)]\nmod tests {{\n    {CALL}}}\n"),
    ] {
        assert_eq!(found(&[(CHECK, no_reason)]), Vec::<String>::new(), "{no_reason}");
    }
}

#[test]
fn knows_a_script_by_each_ending() {
    for ending in ENDINGS {
        for name in [format!("\"{ending}\""), format!("\"web/a{ending}\""), format!("r#\"a{ending}\"#")] {
            let check = format!("const READ: &str = {name};\n{CALL}");
            assert_eq!(found(&[(CHECK, &check)]).len(), 1, "{name}");
        }
    }
    for name in ["\"a.rs\"", "\"a.ts is read\"", "\"a.json\""] {
        assert!(found(&[(CHECK, &format!("const READ: &str = {name};\n{CALL}"))]).is_empty(), "{name}");
    }
}

#[test]
fn knows_each_reader_and_each_cut() {
    for reader in READERS {
        assert!(refused_for(&format!("fn read(text: &str) {{ {reader}(text); }}\n"), &format!("`{reader}`")));
    }
    let counts = ["2, ", "parts, ", "self.parts + 1, ", "\n        2,\n        "];
    let counted = COUNTED.iter().flat_map(|cut| counts.map(|count| format!(".{cut}({count}")));
    for cut in CUTS.iter().map(|cut| format!(".{cut}(")).chain(counted) {
        for at in [
            "'('",
            "'{'",
            "\"(\"",
            "\"{\"",
            "\"call(\"",
            "\"new URL(\"",
            "\"call(\\\"\"",
            "r#\"call(\"\"#",
            "\"call<\"",
        ] {
            for given in
                [at.to_owned(), format!("&{at}"), format!("\n        {at},\n    "), format!("[{at}, \")\"]")]
            {
                assert!(
                    refused_for(&cutting(&format!("{cut}{given})")), &format!("`{at}`")),
                    "{cut} {given}"
                );
            }
        }
        for at in ["')'", "\")\"", "\" (\"", "\"</\"", "\"call\"", "\"call()\"", "\"Vec::<\"", "|c| c == '{'"]
        {
            assert!(!refused_for(&cutting(&format!("{cut}{at})")), ""), "{cut} {at}");
        }
    }
    // Each by its name, so that one taken off a list is missed here.
    for cut in [
        ".rfind('(')",
        ".rsplit('(')",
        ".rsplit_once('(')",
        ".split_inclusive('(')",
        ".split_terminator('(')",
        ".rsplit_terminator('(')",
        ".rmatch_indices('(')",
        ".splitn(2, '(')",
        ".rsplitn(2, '(')",
    ] {
        assert!(refused_for(&cutting(cut), "cuts it at `'('`"), "{cut}");
    }
    for list in ["['{', '}']", "['}', '{']", "&[',', '{'][..]", "[\n        ')',\n        '(',\n    ]"] {
        assert!(refused_for(&cutting(&format!(".split({list})")), "cuts it at"), "{list}");
    }
    // Another method's argument is no cut, whatever was cut before it.
    for other in [
        ".split(',').contains('{')",
        ".split(',').contains(\"{\")",
        ".starts_with(\"call(\")",
        ".starts_with(\"(\")",
        ".my_split('(')",
        ".my_splitn(2, '(')",
        ".replacen(',', \"(\", 1)",
        ".replacen(from, \"(\", 1)",
        ".splitn(2, ',')",
        ".rsplitn(2, \")\")",
        ".splitn(2, of(text, '('))",
    ] {
        assert!(!refused_for(&cutting(other), ""), "{other}");
    }
}

/// Word for word what the review of #1903 found refused.
#[test]
fn a_counted_cut_that_has_closed_is_given_nothing_more() {
    for cut in COUNTED {
        for closed in [
            format!("of(line.{cut}(2, sep), \"(\")"),
            format!("let a = line.{cut}(2, sep); let b = [a, \"(\"];"),
        ] {
            assert!(!refused_for(&format!("fn read(line: &str) {{ {closed} }}\n"), ""), "{closed}");
        }
    }
}

#[test]
fn only_the_checks_own_tests_ask() {
    let check = format!("{SCRIPT}{CALL}");
    let inline = format!("{check}#[cfg(test)]\nmod tests {{\n{ASKING}}}\n");
    assert!(found(&[(CHECK, &inline)]).is_empty());
    let beside = format!("{check}{NAMED}");
    assert!(found(&[(CHECK, &beside), (TESTS, ASKING)]).is_empty());
    for not in [
        "// in_every_layout(PIECE, READ, &[], seen);\n",
        "const A: &str = \"in_every_layout(\";\n",
        "use crate::scan::in_every_layout;\n",
        "#[test]\nfn in_every_layout() {}\n",
        "#[test]\nfn hard() {\n    at_the_edges(BAD, Strings::Skipped, seen);\n}\n",
    ] {
        assert_eq!(found(&[(CHECK, &beside), (TESTS, not)]).len(), 1, "{not}");
    }
    // Another module's tests are not its own.
    let other = format!("#[path = \"a_tests.rs\"]\nmod part;\n{check}");
    assert_eq!(found(&[(CHECK, &other), (TESTS, ASKING)]).len(), 1);
}

/// `affected_web_reads.rs` reads both.
#[test]
fn a_check_that_reads_rust_and_scripts_is_asked_for_both_helpers() {
    let rust = "#[test]\nfn hard() {\n    at_the_edges(BAD, Strings::Skipped, seen);\n}\n";
    let check = format!("{SCRIPT}{CALL}fn rust(text: &str) {{ blank_literals(text); }}\n{NAMED}");
    let missing = |tests: &str| {
        let files = [CHECK.to_owned(), TESTS.to_owned()];
        let read = |file: &str| Some(if file == CHECK { check.clone() } else { tests.to_owned() });
        (super::super::problems(&files, &[], read).len(), problems(&files, &[], read).len())
    };
    assert_eq!(missing(""), (1, 1));
    assert_eq!(missing(rust), (0, 1));
    assert_eq!(missing(ASKING), (1, 0));
    assert_eq!(missing(&format!("{rust}{ASKING}")), (0, 0));
}

#[test]
fn leaves_out_the_readers_and_the_tests_and_not_itself() {
    let check = format!("{SCRIPT}{CALL}");
    for file in ["scan.rs", "scan_text.rs", "scan_edges_scripts.rs", "a_tests.rs"] {
        assert!(found(&[(&format!("xtask/src/{file}"), &check)]).is_empty(), "{file}");
    }
    assert!(found(&[("crates/a/src/lib.rs", &check)]).is_empty());
    for file in ["hard_cases.rs", "hard_cases_scripts.rs", "security/scan.rs"] {
        assert_eq!(found(&[(&format!("xtask/src/{file}"), &check)]).len(), 1, "{file}");
    }
}

#[test]
fn the_list_of_those_not_asked_only_gets_shorter() {
    let listed = [(CHECK, "a reason")];
    let check = format!("{SCRIPT}{CALL}");
    assert!(found_with(&listed, &[(CHECK, &check)]).is_empty());
    let asked = format!("{check}#[cfg(test)]\nmod tests {{\n{ASKING}}}\n");
    for tree in [vec![(CHECK, asked.as_str())], vec![(CHECK, CALL)], vec![]] {
        let refused = found_with(&listed, &tree);
        assert!(refused.len() == 1 && refused[0].contains("`NOT_ASKED_OF_SCRIPTS` has "), "{refused:?}");
        assert!(refused[0].contains("take it off the list"), "{refused:?}");
    }
}

#[test]
fn is_asked_the_hard_cases_itself() {
    at_the_edges("fn read(text: &str) { text.split(\"call(\"); }", Strings::Skipped, |text| {
        !found(&[(CHECK, &format!("{SCRIPT}{text}"))]).is_empty()
    });
    at_the_edges("const READ: &str = \"live.mjs\";", Strings::Skipped, |text| {
        !found(&[(CHECK, &format!("{CALL}{text}"))]).is_empty()
    });
    at_the_edges(ASKING, Strings::Skipped, |text| {
        found(&[(CHECK, &format!("{SCRIPT}{CALL}{NAMED}")), (TESTS, text)]).is_empty()
    });
}
