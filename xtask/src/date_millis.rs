//! Static gate: a script, a step, a flow or the shell in a test of `tools/` never asks `date` for a part of a second with
//! `%3N`. Ubuntu 26.04's `date` is the one of Rust's coreutils, whose release 0.10.0 leaves the zeros in front out: a
//! time in the first tenth of a second lies up to 0.9 s ahead, now and then (issue 1174). `%N` alone is right in both.

use std::path::Path;

use regex_lite::Regex;

use crate::agent_reading::is_a_flow;
use crate::scan::strip_hash_comments;

/// `date` as a command.
const ASKED: &str = r"(?:^|[^\w.-])(date)\s";
/// A piece of its words, up to the end of the command: the `)` of a substitution among them does not end it.
const WORD: &str = r#"[$<]\((?:[^()\n]|\([^()\n]*\))*\)|"[^"\n]*"|'[^'\n]*'|\\[\s\S]|[^;|&)`"'\\\n]"#;
/// One more where no backtick starts the command: a pair of them is a substitution there, and not its end.
const IN_BACKTICKS: &str = r"`[^`\n]*`";
/// A format with a width before its `N`.
const WITH_A_WIDTH: &str = r"\+[\s\S]*%[-_0^#+]*[0-9]+N";

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let (Ok(asked), Ok(words), Ok(words_with_backticks), Ok(with_a_width)) = (
        Regex::new(ASKED),
        Regex::new(&format!("^(?:{WORD})*")),
        Regex::new(&format!("^(?:{IN_BACKTICKS}|{WORD})*")),
        Regex::new(WITH_A_WIDTH),
    ) else {
        return vec!["xtask/src/date_millis.rs: one of its patterns is no regular expression".to_owned()];
    };
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| scanned(file)) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if !text.contains("date") {
            continue;
        }
        // A flow is read whole: a `#` starts a heading there.
        let code = if is_a_flow(file) { text } else { strip_hash_comments(&text) };
        let mut from = 0;
        while let Some(command) = asked.captures_at(&code, from) {
            let (Some(whole), Some(name)) = (command.get(0), command.get(1)) else { break };
            let before = code.get(..name.start()).unwrap_or_default();
            let in_backticks =
                before.chars().rev().take_while(|c| *c != '\n').filter(|c| *c == '`').count() % 2 == 1;
            let words = if in_backticks { &words } else { &words_with_backticks };
            let words =
                words.find(code.get(whole.end()..).unwrap_or_default()).map_or("", |words| words.as_str());
            from = whole.end() + words.len();
            if with_a_width.is_match(words) {
                let line = 1 + before.matches('\n').count();
                problems.push(format!(
                    "{file}:{line}: Ubuntu 26.04's `date` prints 7 ms as `700` for `%3N`, and so for any `%<digits>N`. \
                     For milliseconds take `now=$(date +%s%N)` and `${{now%??????}}`"
                ));
            }
        }
    }
    problems
}

fn scanned(file: &str) -> bool {
    file.ends_with(".sh") || crate::workflows::holds_steps(file) || is_a_flow(file) || in_python(file)
}

/// Whether it is a test in Python, whose stand-ins are written in shell.
fn in_python(file: &str) -> bool {
    file.starts_with("tools/") && file.ends_with("_test.py")
}

#[cfg(test)]
#[path = "date_millis_tests.rs"]
mod tests;
