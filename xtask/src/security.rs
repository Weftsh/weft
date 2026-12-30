//! Static checks each made for one hole a review found, so the hole cannot come back: each check has a file of its own
//! in `security/` and its reason there. `cargo xtask check` runs them all through `shape`, which `build.rs` writes from
//! the files that are there, so a check is added by adding its file and nothing else.

use std::path::Path;

use crate::only_tests_build::TestFiles;
use crate::scan::{blank_literals, strip_comments_preserving_newlines};

include!(concat!(env!("OUT_DIR"), "/checks.rs"));

pub(crate) use shipped_and_walked::included;

/// What an item only tests build stands under: `test` alone, or with more that has to hold.
const TEST_ITEM: [&str; 2] = ["#[cfg(test)]", "#[cfg(all(test,"];

/// A file of what ships: its path, and its text with its comments and what only tests build blanked, so a check reads
/// code alone and its line numbers are the file's.
type Code = (String, String);

/// The non-test Rust files of the crates and the programs, and the install scripts.
fn code(root: &Path, files: &[String]) -> Vec<Code> {
    let ours = |file: &&String| {
        let rust = file.starts_with("bins/") || file.starts_with("crates/");
        let tests = file.ends_with("tests.rs") || file.contains("/tests/") || file.contains("/tests_");
        (rust && file.ends_with(".rs") && !tests) || (file.starts_with("install/") && file.ends_with(".sh"))
    };
    files
        .iter()
        .filter(ours)
        .filter_map(|file| {
            Some((file.clone(), without_comment_lines(&std::fs::read_to_string(root.join(file)).ok()?)))
        })
        .collect()
}

/// `text` without the lines that are a comment and nothing else, nor its test items. By its lines alone, so a line of a
/// string that starts with `//` goes too: a check that reads strings takes the comments out first, by
/// `strip_comments_preserving_newlines`, and then asks `without_tests`.
pub(crate) fn without_comment_lines(text: &str) -> String {
    let ships = without_tests(text);
    let lines =
        ships.lines().map(|line| if line.trim_start().starts_with("//") { "" } else { line.trim_end() });
    lines.collect::<Vec<_>>().join("\n")
}

/// What of `text` ships: all but each item under `#[cfg(test)]`, which may stand anywhere in it. Each line taken out is
/// left empty, so line numbers hold, and each other line is as it is written, comments too.
pub(crate) fn without_tests(text: &str) -> String {
    let lines = text.lines().zip(in_tests(text)).map(|(line, test)| if test { "" } else { line });
    lines.collect::<Vec<_>>().join("\n")
}

/// The other half of `text`: each item under `#[cfg(test)]` as it is written, comments too, and each other line empty.
pub(crate) fn only_tests(text: &str) -> String {
    let lines = text.lines().zip(in_tests(text)).map(|(line, test)| if test { line } else { "" });
    lines.collect::<Vec<_>>().join("\n")
}

/// Whether each line of `text` is one of a test item: to the end of its line when it is one (`mod tests;`), else to the
/// brace that closes it, which rustfmt puts under the item's first letter. A brace in a string or a comment closes none.
fn in_tests(text: &str) -> Vec<bool> {
    // Most files hold no test item, and reading comments out of every one is most of what this would take.
    if !TEST_ITEM.iter().any(|item| text.contains(item)) {
        return vec![false; text.lines().count()];
    }
    in_tests_of_code(&blank_literals(&strip_comments_preserving_newlines(text)))
}

/// The same of `code`, a text whose comments and strings are blanked.
pub(crate) fn in_tests_of_code(code: &str) -> Vec<bool> {
    // The indentation of the test item being passed over, and whether its body has begun.
    let mut testing: Option<(&str, bool)> = None;
    let mut lines = Vec::new();
    for line in code.lines().map(str::trim_end) {
        let code = line.trim_start();
        let indent = line.strip_suffix(code).unwrap_or_default();
        let within = testing.is_some() || TEST_ITEM.iter().any(|item| code.starts_with(item));
        lines.push(within);
        testing = match testing {
            // On one line with its item, it is over with it: what follows ships.
            None if within && code.ends_with([';', ',', '}']) => None,
            None => within.then_some((indent, code.ends_with('{'))),
            Some((of, false))
                if indent == of && !code.starts_with('#') && code.ends_with([';', ',', '}']) =>
            {
                None
            }
            Some((of, false)) => Some((of, code.ends_with('{'))),
            Some((of, true)) if indent == of && code.starts_with('}') => None,
            Some(within) => Some(within),
        };
    }
    lines
}

/// The line `at`, a byte offset into `text`, is on, counted from one.
pub(crate) fn line_of(text: &str, at: usize) -> usize {
    text.get(..at).map_or(0, |before| before.matches('\n').count()) + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::{Strings, at_the_edges};

    /// The build finds the checks: this holds that it found them, and that each is asked.
    #[test]
    fn asks_every_check_that_is_there_once() {
        let written = include_str!(concat!(env!("OUT_DIR"), "/checks.rs"));
        let folder = crate::own_tree::file("xtask/src/security");
        let mut checks = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if std::fs::read_to_string(&path).unwrap().contains("fn shape(") {
                let check = path.file_stem().unwrap().to_str().unwrap();
                let asked = format!("problems.extend({check}::shape(");
                assert_eq!(written.matches(&asked).count(), 1, "{check} is not asked once: {written}");
                checks += 1;
            }
        }
        assert!(checks > 2, "{written}");
    }

    #[test]
    fn reads_the_code_after_a_test_module_and_none_of_the_tests() {
        let text = "#[cfg(test)]\n#[path = \"a_tests.rs\"]\nmod a;\nfn one() {} // said\n// two\n\
                    #[cfg(test)]\nmod tests {\n    fn three() {\n    }\n}\nfn four() {}";
        assert_eq!(without_comment_lines(text), "\n\n\nfn one() {} // said\n\n\n\n\n\n\nfn four() {}");
        let field = "struct A {\n    #[cfg(test)]\n    b: B,\n    c: C,\n}";
        assert_eq!(without_comment_lines(field), "struct A {\n\n\n    c: C,\n}");
        let one_line =
            "#[cfg(test)] mod a;\nfn one() {}\n#[cfg(test)] mod b {\n    fn two() {}\n}\nfn three() {}";
        assert_eq!(without_comment_lines(one_line), "\nfn one() {}\n\n\n\nfn three() {}");
        let of_linux = "#[cfg(all(test, target_os = \"linux\"))]\nmod tests {\n}\n#[cfg(any(test, unix))]\nfn ships() {}";
        assert_eq!(without_comment_lines(of_linux), "\n\n\n#[cfg(any(test, unix))]\nfn ships() {}");
    }

    #[test]
    fn gives_each_line_to_one_half() {
        let text = "fn one() {}\r\n#[cfg(test)]\r\nmod a; // why\r\nfn two() {}\r\n#[cfg(test)]\r\nmod tests {\r\n    \
                    // said\r\n    const S: &str = r#\"{\r\n}\r\n\"#;\r\n}\r\nfn three() {}\r\n";
        assert_eq!(without_tests(text), "fn one() {}\n\n\nfn two() {}\n\n\n\n\n\n\n\nfn three() {}");
        assert_eq!(
            only_tests(text),
            "\n#[cfg(test)]\nmod a; // why\n\n#[cfg(test)]\nmod tests {\n    // said\n    const S: &str = r#\"{\n}\n\
             \"#;\n}\n"
        );
    }

    #[test]
    fn is_asked_the_hard_cases() {
        let item = "#[cfg(test)]\nfn early() {\n    let brace = 1;\n}";
        at_the_edges(item, Strings::Skipped, |text| only_tests(text).contains("let brace"));
    }
}
