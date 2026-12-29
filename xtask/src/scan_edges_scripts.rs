//! The layouts every check that reads a call or an object in TypeScript or JavaScript is asked by its own tests, through
//! `in_every_layout`: a check that knows only the one its author looked at takes every other for nothing there (#1864).
//! `scan_edges.rs` is the same for Rust.
//!
//! A piece it cannot read fails the test that asks with it, and never just gets fewer layouts (#1879).

use super::strip_all_ts_comments;

/// The text of a page that holds what opens a comment elsewhere, right before a call: a reader that cuts there loses it.
const BEHIND_LINE_MARK: &str = "behind // in a page";
const BEHIND_BLOCK_MARK: &str = "behind /* in a page";

/// An object inside the one a check reads.
const NESTED: &str = "env: { X: \"1\" }";

/// Holds that a check does not pass over `read`, the text it reads in `piece`, in any layout that may stand in:
/// `"vps-size"` in `answersOf<T>("vps-size", "m")`. `seen` says whether the check found that text or said that it cannot
/// read it. Nor may it take the text of a page for the call (`<p>One call</p>`), where `piece` calls a plain word.
/// `passed_over` names the layouts that it means to pass over and the texts that it means to take, each with why.
pub(crate) fn in_every_layout(
    piece: &str,
    read: &str,
    passed_over: &[(&str, &str)],
    seen: impl Fn(&str) -> bool,
) {
    let wrong = misled_by_layouts(piece, read, passed_over, seen);
    assert!(wrong.is_empty(), "the check is misled about {read} in\n{piece}\n  - {}", wrong.join("\n  - "));
}

/// Each layout that misleads the check, with the text it was asked with, and each of `passed_over` that is not right.
pub(crate) fn misled_by_layouts(
    piece: &str,
    read: &str,
    passed_over: &[(&str, &str)],
    seen: impl Fn(&str) -> bool,
) -> Vec<String> {
    if !seen(piece) {
        return vec![format!("the piece as it is, in no other layout: not seen in {piece:?}")];
    }
    let (asked, texts) = (layouts(piece, read), texts_of_a_page(piece));
    let meant = |layout: &str| passed_over.iter().any(|(name, _)| *name == layout);
    let mut wrong = Vec::new();
    for (layout, text) in &asked {
        match (meant(layout), seen(text)) {
            (false, false) => {
                let mend = if [BEHIND_LINE_MARK, BEHIND_BLOCK_MARK].contains(layout) {
                    ". The check lost a call behind the text of a page: take comments out with \
                     `strip_all_ts_comments`, which knows that text"
                } else {
                    ""
                };
                wrong.push(format!("{layout}: neither found nor said to be unread in {text:?}{mend}"));
            }
            (true, true) => {
                wrong.push(format!("{layout}: said to be passed over, and the check sees it in {text:?}"));
            }
            _ => {}
        }
    }
    for (layout, text) in &texts {
        match (meant(layout), seen(text)) {
            (false, true) => wrong.push(format!(
                "{layout}: the check took the text of a page for a call in {text:?}: find calls with \
                 `affected::web_reads::calls`, which knows that text"
            )),
            (true, false) => {
                wrong.push(format!(
                    "{layout}: said to be passed over, and the check takes no call from {text:?}"
                ));
            }
            _ => {}
        }
    }
    for (name, why) in passed_over {
        if why.trim().is_empty() {
            wrong.push(format!("{name}: say why the check passes it over"));
        }
        if !asked.iter().chain(&texts).any(|(layout, _)| layout == name) {
            wrong.push(format!("{name}: said to be passed over, and not asked of this piece"));
        }
    }
    wrong
}

/// `piece` in each other layout that `read` may stand in, by the layout's name.
fn layouts(piece: &str, read: &str) -> Vec<(&'static str, String)> {
    assert_eq!(piece.matches(read).count(), 1, "{read} has to stand in the piece once: {piece}");
    assert!(
        !has_a_comment(piece),
        "a comment stands in the piece, and may hide what a layout adds: take it out, as comments are asked anyway: {piece}"
    );
    let (before, after) = piece.split_once(read).unwrap_or_default();
    // A text hides only what is on its line, so it stands on that of the code.
    let code = piece.trim_start();
    let lines = piece.strip_suffix(code).unwrap_or_default();
    let mut asked = vec![
        ("next line", format!("{before}\n  {read}{after}")),
        ("block comment", format!("{before}/* why */ {read}{after}")),
        ("line comment", format!("{before}\n  // why, \"so\"\n  {read}{after}")),
        ("by a name", format!("{before}SAID{after}")),
        (BEHIND_LINE_MARK, format!("{lines}<p>a // b</p>; {code}")),
        (BEHIND_BLOCK_MARK, format!("{lines}<p>Disallow: /*</p>; {code}; <p>*/5 * * * *</p>")),
    ];
    if let Some(said) = read.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) {
        // One character short, so that finding the rest does not pass for finding it.
        let mut short = said.to_owned();
        short.pop();
        asked.push(("backticks", format!("{before}`{said}`{after}")));
        asked.push(("put together", format!("{before}\"{short}\" + more{after}")));
    }
    if let Some(name) = called(before) {
        asked.push(("type arguments", format!("{name}<() => Size>({read}{after}")));
        asked.push(("no type arguments", format!("{name}({read}{after}")));
    }
    if is_a_value(before) && !goes_on(after) {
        let rest = rest_of_object(after);
        assert!(
            rest.is_some(),
            "cannot tell where the object around {read} ends: close it, with no regular expression or division behind \
             {read}: {piece}"
        );
        let (others, end) = rest.unwrap_or_default();
        if !others.is_empty() {
            asked.push(("nested object between", format!("{before}{read}, {NESTED}{after}")));
        }
        asked.push(("nested object behind", format!("{before}{read}{others}, {NESTED} {end}")));
    }
    asked
}

/// What a page may say with the word that `piece` calls, which is no call, by the text's name. None for a name that is no
/// plain word (`answersOf`, `posthog.init`): no page says it.
fn texts_of_a_page(piece: &str) -> Vec<(&'static str, String)> {
    let Some(word) = plain_word_called(piece) else { return Vec::new() };
    vec![
        ("a page's word", format!("<p>One {word}</p>")),
        ("a page's word before a tag", format!("<p>One {word} <b>now</b></p>")),
        ("a page's word before a break", format!("<p>One {word}<br />each</p>")),
        ("a page's word before brackets", format!("<p>One {word} (\"GET\" or \"POST\") each</p>")),
    ]
}

/// The first lower-case word that `piece` calls. The bracket of `if (` and `for (` stands apart, and is no call's.
fn plain_word_called(piece: &str) -> Option<&str> {
    let opened = outside_strings(piece).filter_map(|(at, c)| if c == '(' { piece.get(..=at) } else { None });
    opened.filter(|before| !before.ends_with(" (")).find_map(|before| {
        let name = called(before)?;
        let ahead = name.trim_end_matches(|c: char| c.is_ascii_lowercase());
        let whole = !ahead.ends_with(|c: char| c.is_alphanumeric() || "_$.".contains(c));
        name.get(ahead.len()..).filter(|word| whole && !word.is_empty())
    })
}

/// `before` up to the name of the call whose `(` it ends with, that name included and its type arguments not.
fn called(before: &str) -> Option<&str> {
    let callee = before.trim_end().strip_suffix('(')?.trim_end();
    let name = if callee.ends_with('>') { before_types(callee)?.trim_end() } else { callee };
    name.ends_with(|c: char| c.is_alphanumeric() || "_$".contains(c)).then_some(name)
}

/// What stands before the type arguments `callee` ends with. The `>` of a function's type (`() => Size`) closes none.
fn before_types(callee: &str) -> Option<&str> {
    let mut open = 0_usize;
    for (at, c) in callee.char_indices().rev() {
        let before = callee.get(..at)?;
        match c {
            '>' if !before.ends_with('=') => open += 1,
            '<' => open = open.checked_sub(1)?,
            _ => {}
        }
        if open == 0 {
            return Some(before);
        }
    }
    None
}

/// Whether a comment stands in `piece`. The reader leaves in what may be text of a page (`1/* why */`, `name:// why`), so
/// each mark is set apart first. In a string that makes no comment of it.
fn has_a_comment(piece: &str) -> bool {
    let apart = piece.replace("/*", " /*").replace("*/", "*/ ").replace("://", ": //");
    strip_all_ts_comments(&apart) != apart
}

/// Whether `before` ends with a key of an object and its `:`. The key is a word, a string or computed (`[key]`).
fn is_a_value(before: &str) -> bool {
    let Some(key) = before.trim_end().strip_suffix(':').map(str::trim_end) else { return false };
    let follows = |ahead: &str| ahead.trim_end().ends_with(['{', ',']);
    let opens = match key.chars().next_back() {
        Some(quote @ ('"' | '\'')) => quote,
        Some(']') => '[',
        _ => {
            let ahead = key.trim_end_matches(|c: char| c.is_alphanumeric() || "_$-".contains(c));
            return ahead.len() < key.len() && follows(ahead);
        }
    };
    key.rmatch_indices(opens).any(|(at, _)| {
        let (ahead, whole) = key.split_at(at);
        let inside = whole.strip_prefix(opens).unwrap_or_default();
        let is_one = if opens == '[' {
            closing(inside).is_some_and(|end| end + 1 == inside.len())
        } else {
            !inside.is_empty() && outside_strings(whole).next().is_none()
        };
        is_one && follows(ahead)
    })
}

/// Whether the value that `after` stands behind is not whole yet: `SIZE` in `SIZE + 1`.
fn goes_on(after: &str) -> bool {
    !after.trim_start().is_empty() && !after.trim_start().starts_with([',', '}'])
}

/// The keys behind a value that `after` stands behind, without a comma at their end, and the rest from the `}` of their
/// object on. `None` where no `}` surely closes it: a `/` may open a regular expression, whose brackets and quotes are
/// none.
fn rest_of_object(after: &str) -> Option<(&str, &str)> {
    let (others, end) = after.split_at_checked(closing(after)?)?;
    let clear = end.starts_with('}') && outside_strings(others).all(|(_, c)| c != '/');
    clear.then(|| (others.trim_end().trim_end_matches(','), end))
}

/// Where the bracket stands that closes what `text` is the inside of.
fn closing(text: &str) -> Option<usize> {
    let mut open = 0_usize;
    for (at, c) in outside_strings(text) {
        match c {
            '(' | '[' | '{' => open += 1,
            ')' | ']' | '}' if open == 0 => return Some(at),
            ')' | ']' | '}' => open -= 1,
            _ => {}
        }
    }
    None
}

/// Each character of `text` that is in no string, nor a quote of one, and where it stands.
fn outside_strings(text: &str) -> impl Iterator<Item = (usize, char)> {
    let (mut quote, mut escaped) = (None, false);
    text.char_indices().filter(move |(_, c)| {
        match quote {
            Some(_) if escaped => escaped = false,
            Some(_) if *c == '\\' => escaped = true,
            Some(end) if *c == end => quote = None,
            None if "\"'`".contains(*c) => quote = Some(*c),
            None => return true,
            _ => {}
        }
        false
    })
}

#[cfg(test)]
#[path = "scan_edges_scripts_tests.rs"]
mod tests;
