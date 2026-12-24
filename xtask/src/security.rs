//! Static checks each made for one hole a review found, so the hole cannot come back: each check has a file of its own
//! in `security/` and its reason there. `cargo xtask check` runs them all through `shape`, which `build.rs` writes from
//! the files that are there, so a check is added by adding its file and nothing else.

use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/checks.rs"));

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
            Some((file.clone(), without_tests(&std::fs::read_to_string(root.join(file)).ok()?)))
        })
        .collect()
}

/// `text` without its comments, nor each item under `#[cfg(test)]`: to the end of its line when it is one (`mod
/// tests;`), else to the brace that closes it, which rustfmt puts under the item's first letter.
pub(crate) fn without_tests(text: &str) -> String {
    let mut lines = Vec::new();
    // The indentation of the test item being passed over, and whether its body has begun.
    let mut testing: Option<(&str, bool)> = None;
    // Where a comment was taken out, the space before it is still there.
    for line in text.lines().map(str::trim_end) {
        let code = line.trim_start();
        let indent = line.strip_suffix(code).unwrap_or_default();
        testing = match testing {
            // On one line with its item, it is over with it: what follows ships.
            None if code.starts_with("#[cfg(test)]") && code.ends_with([';', ',', '}']) => None,
            None if code.starts_with("#[cfg(test)]") => Some((indent, code.ends_with('{'))),
            None => {
                lines.push(if code.starts_with("//") { "" } else { line });
                continue;
            }
            Some((of, false))
                if indent == of && !code.starts_with('#') && code.ends_with([';', ',', '}']) =>
            {
                None
            }
            Some((of, false)) => Some((of, code.ends_with('{'))),
            Some((of, true)) if indent == of && code.starts_with('}') => None,
            Some(within) => Some(within),
        };
        lines.push("");
    }
    lines.join("\n")
}

/// The line `at`, a byte offset into `text`, is on, counted from one.
fn line_of(text: &str, at: usize) -> usize {
    text.get(..at).map_or(0, |before| before.matches('\n').count()) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The build finds the checks: this holds that it found them, and that each is asked.
    #[test]
    fn asks_every_check_that_is_there_once() {
        let written = include_str!(concat!(env!("OUT_DIR"), "/checks.rs"));
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/security");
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
        assert_eq!(without_tests(text), "\n\n\nfn one() {} // said\n\n\n\n\n\n\nfn four() {}");
        let field = "struct A {\n    #[cfg(test)]\n    b: B,\n    c: C,\n}";
        assert_eq!(without_tests(field), "struct A {\n\n\n    c: C,\n}");
        let one_line =
            "#[cfg(test)] mod a;\nfn one() {}\n#[cfg(test)] mod b {\n    fn two() {}\n}\nfn three() {}";
        assert_eq!(without_tests(one_line), "\nfn one() {}\n\n\n\nfn three() {}");
    }
}
