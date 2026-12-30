//! The hard questions every check that reads Rust is asked by its own tests, through `at_the_edges`: a quote, a comment,
//! a string or a `<` that opens no type may neither hide what the check looks for nor pass for it. `crate::hard_cases`
//! refuses a check whose tests do not ask them.

/// Whether a check reads what strings hold.
#[derive(Clone, Copy)]
pub(crate) enum Strings {
    /// What it looks for is code, and in a string it is none.
    Skipped,
    /// What it looks for is in strings itself, for the reason given.
    Read(&'static str),
}

/// What may stand before the piece of Rust a check looks for: each has misled a check, or a reader, here.
const BEFORE: [&str; 10] = [
    "// it's \"\n",
    "/* \" */\n",
    "/* it's /* \" */ '\"' */\n",
    "const C: char = '\"';\n",
    "const B: u8 = b'\"';\n",
    "const S: &str = \"/* // \\\"\";\n",
    "const R: &str = r#\"/* \" \"#;\n",
    "const U: &str = \"https://weft.sh/*\";\n",
    "fn same<'a>(text: &'a str) -> &'a str { text }\n",
    "fn less(a: u64, b: u8) -> bool { a < b as u64 }\n",
];

/// Holds that a check finds `bad`, a piece of Rust it looks for, wherever that is code, and nowhere else. `seen` says
/// whether the check finds it in a text.
pub(crate) fn at_the_edges(bad: &str, strings: Strings, seen: impl Fn(&str) -> bool) {
    let wrong = misled(bad, strings, seen);
    assert!(wrong.is_empty(), "the check is misled about\n{bad}\n  - {}", wrong.join("\n  - "));
}

/// Each text that misleads the check, and how.
pub(crate) fn misled(bad: &str, strings: Strings, seen: impl Fn(&str) -> bool) -> Vec<String> {
    let behind: String = bad.lines().map(|line| format!("// {line}\n")).collect();
    let mut wrong = Vec::new();
    for before in BEFORE {
        if !seen(&format!("{before}{bad}\n")) {
            wrong.push(format!("not found after {before:?}"));
        }
        for (comment, text) in [("/* */", format!("/*\n{bad}\n*/\n")), ("//", behind.clone())] {
            if seen(&format!("{before}{text}")) {
                wrong.push(format!("found in a comment ({comment}) after {before:?}"));
            }
        }
    }
    match strings {
        Strings::Read(why) => assert!(!why.trim().is_empty(), "say why the check reads strings"),
        Strings::Skipped => {
            for before in ["const F: &str = r##\"\n", "const F: &[u8] = br##\"\n"] {
                if seen(&format!("{before}{bad}\n\"##;\n")) {
                    wrong.push(format!("found in a string after {before:?}"));
                }
            }
        }
    }
    wrong
}

#[cfg(test)]
#[path = "scan_edges_tests.rs"]
mod tests;
