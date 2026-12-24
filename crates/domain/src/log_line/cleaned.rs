//! Text that may leave the server: whatever could be a value, an email, an address, a host's name or a key is replaced by
//! a word for what it was. In doubt more is replaced, never less: `main.rs` reads like a host's name, so it goes.

use super::MOST_CHARS;
use super::encoded::read_both_ways;
use crate::text::kept_chars;

const QUOTED: &str = "[quoted]";
const URL: &str = "[url]";
const EMAIL: &str = "[email]";
const KEY: &str = "[token]";
const ADDRESS: &str = "[address]";
const HOST: &str = "[host]";

/// Enough for any text a person or a program writes: what one round leaves can read as something else in the next (a cut
/// that ends a word early), and each round has less to replace.
const MOST_ROUNDS: usize = 8;

/// How a key starts, of each kind Weft makes and of the vendors it holds keys of. What a key ends with is not looked at,
/// so one that was cut short is found as well.
const KEYS: [&str; 25] = [
    "wbt_",
    "wak1.",
    "wak2.",
    "wsa1.",
    "wse1.",
    "wmc1.",
    "phc_",
    "phx_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "sk_live_",
    "sk_test_",
    "rk_live_",
    "rk_test_",
    "whsec_",
    "dop_v1_",
    "doo_v1_",
    "dor_v1_",
    "AKIA",
    "ASIA",
    // A JWT: `{"` in base64.
    "eyJ",
];

/// The shortest run of hexadecimal or base64 that is taken for a key.
const LONG: usize = 32;

/// Where something to replace starts and ends.
type Span = (usize, usize);

/// What to replace, and the word for it.
pub(super) type Found = (Span, &'static str);

/// `text` with everything that must not leave replaced, and cut at [`MOST_CHARS`]. What comes out is what another round
/// would leave as it is, so cleaning it again changes nothing.
pub(super) fn cleaned(text: &str) -> String {
    let mut text = round(text);
    for _ in 0..MOST_ROUNDS {
        let again = round(&text);
        if again == text {
            return text;
        }
        text = again;
    }
    // Made to be taken apart one layer at a time: none of it leaves.
    QUOTED.to_owned()
}

/// Whether a key of a known kind starts anywhere in `text`.
pub(super) fn holds_a_key(text: &str) -> bool {
    key(text, 0).is_some()
}

/// What needs a word or a mark near it to be found goes first, then what is known by itself.
fn round(text: &str) -> String {
    let text = without(text, read_both_ways(text, quoted_or_named));
    let text = replaced(&text, KEY, key);
    let text = replaced(&text, KEY, long_run);
    let text = replaced(&text, ADDRESS, address);
    kept_chars(&replaced(&text, HOST, host), MOST_CHARS)
}

/// `text` with each span `next` finds from a place on replaced by `word`.
fn replaced(text: &str, word: &'static str, next: impl Fn(&str, usize) -> Option<Span>) -> String {
    without(text, read_both_ways(text, |text| spans(text, word, &next)))
}

/// These read the same text, or the first would take away the word the next one looks for: a quote that a stray mark opens
/// goes with the `WEFT_TOKEN=` in it, an email in a query with the `Bearer` at its end. A quote can also hold the space
/// that would end a URL or a token, so all but quotes read the text with the quotes hidden as well.
fn quoted_or_named(text: &str) -> Vec<Found> {
    let mut found = quotes(text);
    // Every byte a bracket, which the word for a quote ends with as well: all else keeps its place.
    let mut hidden = text.to_owned();
    for ((start, end), _) in &found {
        hidden.replace_range(start..end, &"]".repeat(end - start));
    }
    for text in [text, &hidden] {
        found.extend(spans(text, KEY, bearer));
        found.extend(spans(text, KEY, cookie));
        found.extend(spans(text, URL, url));
        found.extend(spans(text, EMAIL, email));
    }
    found
}

fn quotes(text: &str) -> Vec<Found> {
    let last = ['"', '\'', '`'].map(|mark| (mark, last_closing(text, mark)));
    spans(text, QUOTED, |text, from| quote(text, from, &last))
}

/// Each span `next` finds from a place on, with the `word` for it. An `'s` after one goes with it, or its quote, which
/// then follows a bracket, would read as one that opens.
fn spans(text: &str, word: &'static str, next: impl Fn(&str, usize) -> Option<Span>) -> Vec<Found> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some((start, end)) = next(text, from).filter(|(_, end)| *end > from) {
        let rest = part(text, end, text.len());
        let owned = word != QUOTED && rest.starts_with('\'');
        from = if owned { end + length_of(rest, |c| c == '\'' || c.is_alphanumeric()) } else { end };
        found.push(((start, from), word));
    }
    found
}

/// `text` with each span replaced by its word. Those that overlap go as one, under the word of the one that starts first,
/// or of the one named first when they start together.
fn without(text: &str, mut found: Vec<Found>) -> String {
    found.sort_by_key(|((start, _), _)| *start);
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for ((start, end), word) in found {
        if start >= from {
            out.push_str(part(text, from, start));
            out.push_str(word);
        }
        from = from.max(end);
    }
    out.push_str(part(text, from, text.len()));
    out
}

pub(super) fn part(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end).unwrap_or_default()
}

/// The bytes at the start of `text` that are of characters `of` takes.
fn length_of(text: &str, of: impl Fn(char) -> bool) -> usize {
    text.find(|c| !of(c)).unwrap_or(text.len())
}

/// The first run of characters `of` takes, from `from` on, in which `judge` finds something: it is given where the run
/// starts and the run.
fn in_runs(
    text: &str,
    from: usize,
    of: impl Fn(char) -> bool,
    judge: impl Fn(usize, &str) -> Option<Span>,
) -> Option<Span> {
    let mut at = from;
    loop {
        let rest = part(text, at, text.len());
        let start = at + rest.find(&of)?;
        let end = start + length_of(part(text, start, text.len()), &of);
        if let Some(found) = judge(start, part(text, start, end)) {
            return Some(found);
        }
        at = end;
    }
}

/// Anything in double quotes, single quotes or backticks. A single quote after a letter or a digit is an apostrophe.
fn quote(text: &str, from: usize, last: &[(char, Option<usize>)]) -> Option<Span> {
    let mut before = part(text, 0, from).chars().next_back();
    for (at, c) in part(text, from, text.len()).char_indices() {
        let opens = match c {
            '"' | '`' => true,
            '\'' => !before.is_some_and(char::is_alphanumeric),
            _ => false,
        };
        if opens {
            let last = last.iter().find(|(mark, _)| *mark == c).and_then(|(_, at)| *at);
            return Some((from + at, end_of_quote(text, from + at + 1, c, last)));
        }
        before = Some(c);
    }
    None
}

/// Where what was quoted with `mark` ends, its closing mark included. A quote that does not close on its line hides the
/// rest of it, and every line up to the one with the last mark that could close it: which of those between open and which
/// close is then anyone's guess.
fn end_of_quote(text: &str, start: usize, mark: char, last: Option<usize>) -> usize {
    // The end of the line is looked for only when nothing closes on it: a line can have as many quotes as characters.
    if let Some(closed) = closing(part(text, start, text.len()), mark) {
        return start + closed;
    }
    let line_end = |from: usize| from + length_of(part(text, from, text.len()), |c| c != '\n');
    let end = line_end(start);
    last.filter(|last| *last > end).map_or(end, line_end)
}

/// The last mark in `text` that can close a quote. Looked for once a round, not once a quote: a text can have as many
/// quotes as it has lines.
fn last_closing(text: &str, mark: char) -> Option<usize> {
    text.rmatch_indices(mark).map(|(at, _)| at).find(|at| closes(text, *at, mark))
}

/// Just past the mark that closes a quote on the first line of `text`. None when an escaped mark comes first: a program
/// that escapes means it as text, one that does not means it as the end, and only the rest of the line is sure to hold
/// all of it.
fn closing(text: &str, mark: char) -> Option<usize> {
    let mut chars = text.char_indices().take_while(|(_, c)| *c != '\n');
    while let Some((at, c)) = chars.next() {
        if c == '\\' && chars.next().is_some_and(|(_, escaped)| escaped == mark) {
            return None;
        }
        if c == mark && closes(text, at, mark) {
            return Some(at + 1);
        }
    }
    None
}

/// Whether the mark at `at` can close a quote: a single one before a letter or a digit is the apostrophe of a word in it.
fn closes(text: &str, at: usize, mark: char) -> bool {
    mark != '\'' || !part(text, at + 1, text.len()).starts_with(char::is_alphanumeric)
}

/// A URL to the next space, whatever is in it: user, password, path and query.
fn url(text: &str, from: usize) -> Option<Span> {
    let mark = from + part(text, from, text.len()).find("://")?;
    let before = part(text, from, mark);
    let scheme = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    Some((from + scheme.len(), mark + length_of(part(text, mark, text.len()), |c| !c.is_whitespace())))
}

/// An email address, and whatever else has an `@` with something beside it: `root@box`, `@octocat`. A URL writes the `@`
/// as `%40`. What a URL has is [`url`]'s.
fn email(text: &str, from: usize) -> Option<Span> {
    let around = |c: char| !c.is_whitespace() && !"<>()[]{},;\"`".contains(c);
    in_runs(text, from, around, |start, run| {
        let run = url(run, 0).map_or(run, |(url, _)| part(run, 0, url));
        let run = run.trim_end_matches(['.', ':', '!', '?']);
        let marked = ["@", "%40"].iter().any(|mark| run.contains(mark) && run.len() > mark.len());
        marked.then_some((start, start + run.len()))
    })
}

/// What follows the word `Bearer`, to the next space, and on when that ends with the word as well.
fn bearer(text: &str, from: usize) -> Option<Span> {
    const WORD: &str = "bearer";
    let ends_with_it = |run: &str| {
        let word = run.len().checked_sub(WORD.len()).map(|at| part(run, at, run.len()));
        word.is_some_and(|word| word.eq_ignore_ascii_case(WORD))
    };
    let held = |c: char| c.is_ascii_alphanumeric();
    in_runs(text, from, held, |start, run| {
        // Before anything after it is read: a line can have as many words as characters.
        if !ends_with_it(run) {
            return None;
        }
        let after = start + run.len();
        let between =
            |at| length_of(part(text, at, text.len()), |c| c.is_whitespace() || c == ':' || c == '=');
        let first = after + between(after);
        if first == after {
            return None;
        }
        let (mut at, mut end) = (first, first);
        loop {
            let value = part(text, at, text.len()).split(char::is_whitespace).next()?;
            if value.is_empty() {
                break;
            }
            end = at + value.len();
            if !ends_with_it(value.trim_end_matches([':', '='])) {
                break;
            }
            at = end + between(end);
        }
        value_of(first, part(text, first, end))
    })
}

/// The value of one of Weft's own cookies or settings: `__Host-weft_session=…`, `WEFT_TOKEN=…`.
fn cookie(text: &str, from: usize) -> Option<Span> {
    let held = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    in_runs(text, from, held, |start, name| {
        if !(name.starts_with(crate::HOST_PREFIX) || name.to_ascii_lowercase().contains("weft_")) {
            return None;
        }
        let after = start + name.len();
        let set = part(text, after, text.len()).strip_prefix('=')?;
        let value = set.split(|c: char| c.is_whitespace() || c == ';' || c == ',').next()?;
        value_of(after + 1, value)
    })
}

/// `found`, which starts at `start`, unless there is nothing left in it to replace.
fn value_of(start: usize, found: &str) -> Option<Span> {
    (!found.is_empty() && found != KEY).then_some((start, start + found.len()))
}

/// A key of a kind known by how it starts, from there to the end of what a key can hold.
fn key(text: &str, from: usize) -> Option<Span> {
    let held = |c: char| c.is_ascii_alphanumeric() || "_-.+/=~".contains(c);
    in_runs(text, from, held, |start, run| {
        let run = run.trim_end_matches('.');
        let known = |kind: &&str| run.find(*kind).filter(|at| run.len() > at + kind.len());
        KEYS.iter().filter_map(known).min().map(|at| (start + at, start + run.len()))
    })
}

/// [`LONG`] characters or more of hexadecimal or base64, of either alphabet, with the `=` it is filled up with.
fn long_run(text: &str, from: usize) -> Option<Span> {
    let held = |c: char| c.is_ascii_alphanumeric() || "_-+/".contains(c);
    in_runs(text, from, held, |start, run| {
        let end = start + run.len();
        let end = end + length_of(part(text, end, text.len()), |c| c == '=');
        (end - start >= LONG).then_some((start, end))
    })
}

/// An IP address, with the brackets, the zone and the port it is written with.
fn address(text: &str, from: usize) -> Option<Span> {
    let held = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
    in_runs(text, from, held, |start, run| {
        // What stands around it is not the address: `tcp:203.0.113.7:`. In `::1` and `2001:db8::` two do belong to it.
        let bare = run.strip_prefix(':').filter(|run| !run.starts_with(':')).unwrap_or(run);
        let start = start + run.len() - bare.len();
        let bare = bare.trim_end_matches('.');
        let run = bare.strip_suffix(':').filter(|run| !run.ends_with(':')).unwrap_or(bare);
        let end = start + run.len();
        let (before, after) = (part(text, from, start), part(text, end, text.len()));
        if !(is_v4(run) || is_v6(before, run, after)) {
            return None;
        }
        let end = end + length_with(after, '%', |c| c.is_ascii_alphanumeric());
        let after = part(text, end, text.len());
        if !(before.ends_with('[') && after.starts_with(']')) {
            return Some((start, end));
        }
        let port = length_with(part(after, 1, after.len()), ':', |c| c.is_ascii_digit());
        Some((start - 1, end + 1 + port))
    })
}

/// The bytes at the start of `text` that are `mark` and the characters after it that `of` takes; 0 when there are none.
fn length_with(text: &str, mark: char, of: impl Fn(char) -> bool) -> usize {
    let after = text.strip_prefix(mark).map_or(0, |after| length_of(after, of));
    if after > 0 { mark.len_utf8() + after } else { 0 }
}

/// Four numbers with a dot between each, whatever stands before the first and after the last.
fn is_v4(run: &str) -> bool {
    let parts: Vec<&str> = run.split('.').collect();
    let number = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    parts.windows(4).any(|four| match four {
        [first, second, third, last] => {
            first.ends_with(|c: char| c.is_ascii_digit())
                && number(second)
                && number(third)
                && last.starts_with(|c: char| c.is_ascii_digit())
        }
        _ => false,
    })
}

/// `::`, or more colons than a time of day has. The `d::f` of `std::fs` is no address: it has no digit, and is part of a
/// word.
fn is_v6(before: &str, run: &str, after: &str) -> bool {
    let of_a_word = |c: char| c.is_alphanumeric() || c == '_';
    let in_a_word = before.ends_with(of_a_word) || after.starts_with(of_a_word);
    let written = run.contains("::") || run.matches(':').count() > 2;
    written && (!in_a_word || run.contains(|c: char| c.is_ascii_digit()))
}

/// A host's name: two labels or more, one after the first starting with a letter. `v1.2.3` and `0.5ms` are none. Wider
/// than [`crate::custom_domain::is_hostname`], which it holds all of: an `_`, any letter that is not ASCII, and a name
/// with a number after it go as well.
fn host(text: &str, from: usize) -> Option<Span> {
    let held = |c: char| {
        c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') || !(c.is_ascii() || c.is_whitespace())
    };
    in_runs(text, from, held, |start, run| {
        let name = run.trim_start_matches('.');
        let start = start + run.len() - name.len();
        let name = name.trim_end_matches('.');
        let lettered =
            |label: &str| label.trim_start_matches(['-', '_']).starts_with(|c: char| !c.is_ascii_digit());
        name.split('.').skip(1).any(lettered).then_some((start, start + name.len()))
    })
}
