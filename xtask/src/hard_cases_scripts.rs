//! The half of `crate::hard_cases` on checks that read a call or an object out of TypeScript or JavaScript: their own
//! tests ask them its layouts (`crate::scan::in_every_layout`). Three checks in a row took every layout but the one their
//! author looked at for nothing there (#1811, #1823, #1848).

use super::{asked, is_a_check, named, refused};
use crate::scan::{blank_literals, literals_of, strip_comments_preserving_newlines};
use crate::security::without_tests;

const READERS: [&str; 2] = ["strip_ts_comments", "strip_all_ts_comments"];
const HELPER: &str = "in_every_layout";
/// How the name of a script ends.
const ENDINGS: [&str; 6] = [".ts", ".tsx", ".mjs", ".cjs", ".js", ".astro"];
/// What cuts a text at the string, the character or the list of them it is given.
const CUTS: [&str; 12] = [
    "split",
    "rsplit",
    "split_once",
    "rsplit_once",
    "split_inclusive",
    "split_terminator",
    "rsplit_terminator",
    "match_indices",
    "rmatch_indices",
    "find",
    "rfind",
    "strip_prefix",
];
/// What cuts a text the same way, and is given first into how many pieces.
const COUNTED: [&str; 2] = ["splitn", "rsplitn"];

/// What is wrong with the checks among `files` that read scripts, whose texts `read` gives, and with the list of those
/// `not_asked`.
pub(super) fn problems(
    files: &[String],
    not_asked: &[(&str, &str)],
    read: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    // The readers of `scan.rs` have tests of their own, which ask more than this.
    let checks = files.iter().filter(|file| is_a_check(file) && !file.starts_with("xtask/src/scan"));
    refused(checks, ("NOT_ASKED_OF_SCRIPTS", not_asked), "script", |file| {
        let how = unasked_reader(file, &read(file)?, &read)?;
        Some(format!(
            "reads a script and {how}, and its tests do not ask in which layouts it still sees that: call \
             `crate::scan::in_every_layout` in its `#[cfg(test)]` module"
        ))
    })
}

/// What `file` cuts a script at or reads it with, when its tests do not ask the layouts.
fn unasked_reader(file: &str, text: &str, read: impl Fn(&str) -> Option<String>) -> Option<String> {
    // Most files name no script, and reading comments out of every one is most of what this check would take.
    if !ENDINGS.iter().any(|ending| text.contains(&format!("{ending}\""))) {
        return None;
    }
    let said = strip_comments_preserving_newlines(text);
    let ships = without_tests(&said);
    let literals = literals_of(&ships);
    if !literals.iter().any(|(_, literal)| inside(literal).is_some_and(names_a_script)) {
        return None;
    }
    let code = blank_literals(&ships);
    let how = match READERS.into_iter().find(|reader| named(&code, reader).next().is_some()) {
        Some(reader) => format!("takes its comments out with `{reader}`"),
        None => format!("cuts it at `{}`", cut(&ships, &literals)?),
    };
    (!asked(file, &said, HELPER, read)).then_some(how)
}

fn names_a_script(string: &str) -> bool {
    ENDINGS.iter().any(|ending| string.ends_with(ending))
}

/// The first of the `literals` of `code` at which it cuts a call or an object out of a text.
fn cut<'a>(code: &str, literals: &[(usize, &'a str)]) -> Option<&'a str> {
    let (mut done, mut cuts) = (0, false);
    for (at, literal) in literals {
        let between = code.get(done..*at)?.trim();
        // The next one of a list is what the first one is.
        cuts = cuts && between == "," || is_given_to_a_cut(between);
        if cuts && opens(literal) {
            return Some(literal);
        }
        done = at + literal.len();
    }
    None
}

/// Whether what stands behind `before` is what a cut is given, or the first of the list it is given.
fn is_given_to_a_cut(before: &str) -> bool {
    let call = before.trim_end_matches(|c: char| c.is_whitespace() || "&[".contains(c));
    // The count is a number or a name, so the `(` before it is the call's own, and a `)` before it closes another call.
    let (call, cuts) = match call.strip_suffix(',') {
        Some(counted) => (counted.trim_end_matches(|c| c != '(' && c != ')'), &COUNTED[..]),
        None => (call, &CUTS[..]),
    };
    let Some(call) = call.strip_suffix('(') else { return false };
    cuts.iter().any(|cut| call.strip_suffix(cut).is_some_and(|text| text.ends_with('.')))
}

/// Whether `literal` is where a call or an object opens: `(` or `{` alone, as a character or as a string, or a string
/// that ends in a word and `(`, `("` or `<`. One with `::` in it is Rust.
fn opens(literal: &str) -> bool {
    if ["'('", "'{'"].contains(&literal) {
        return true;
    }
    let Some(string) = inside(literal) else { return false };
    if ["(", "{"].contains(&string) {
        return true;
    }
    let word = ["(", "(\\\"", "(\"", "<"].iter().find_map(|end| string.strip_suffix(end));
    !string.contains("::")
        && word.is_some_and(|word| word.ends_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// What stands between the quotes of `literal`, as it is written. `None` where it is no string.
fn inside(literal: &str) -> Option<&str> {
    let (before, rest) = literal.split_once('"')?;
    (!before.contains('\'')).then(|| rest.rsplit_once('"')).flatten().map(|(string, _)| string)
}

#[cfg(test)]
#[path = "hard_cases_scripts_tests.rs"]
mod tests;
