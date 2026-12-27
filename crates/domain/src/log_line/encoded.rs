//! Text as whoever percent-encoded it reads it. A rule that looks for a mark only as it is typed misses it in a path or a
//! query, so each looks at the text both ways, and what either finds goes.

use super::spans::{Found, part};

/// What `look` finds in `text` as it is typed, and as it reads decoded, each at its place in `text`. Never the second
/// alone: `"50%22 hunter2"` is one quote as it is typed, and `50%203.0.113.7` a whole address.
///
/// `5%5Bearer%20hunter2` is told by neither: decoded, the `B` is a bracket's, and typed, no space comes after the word.
/// So a text in which that happens to a word `starts` knows is read once more, decoded but for those.
pub(super) fn read_both_ways(
    text: &str,
    starts: impl Fn(&str) -> bool,
    look: impl Fn(&str) -> Vec<Found>,
) -> Vec<Found> {
    let mut found = look(text);
    // Most lines have nothing encoded in them, and are not read twice.
    if text.contains('%') {
        let mut read = |(decoded, written): (String, Vec<usize>)| {
            let place = |at: usize| written.get(at).copied().unwrap_or(text.len());
            let there = look(&decoded).into_iter();
            found.extend(there.map(|((start, end), word)| ((place(start), place(end)), word)));
        };
        let whole = decoded(text, |_, _| false);
        let but_for_words = decoded(text, |at, length| takes_from_a_word(text, at + length, &starts));
        if but_for_words.0 != whole.0 {
            read(but_for_words);
        }
        read(whole);
    }
    found
}

/// Whether a word starts with one of the two digits of the encoded byte that ends at `end`.
fn takes_from_a_word(text: &str, end: usize, starts: impl Fn(&str) -> bool) -> bool {
    [1, 2].iter().any(|digits| starts(part(text, end.saturating_sub(*digits), text.len())))
}

/// `text` decoded once, and for each byte of that where in `text` its character is written. An encoded character that
/// `stays`, told by where it is and its length, is left as it is typed.
fn decoded(text: &str, stays: impl Fn(usize, usize) -> bool) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut written = Vec::with_capacity(text.len());
    let mut at = 0;
    while let Some(typed) = part(text, at, text.len()).chars().next() {
        let encoded = character(part(text, at, text.len())).filter(|(_, length)| !stays(at, *length));
        let (c, length) = encoded.unwrap_or((typed, typed.len_utf8()));
        out.push(c);
        written.resize(out.len(), at);
        at += length;
    }
    (out, written)
}

/// The character that `text` starts with when it is an encoded one, and the bytes it is written in. An encoded line break
/// reads as a space: it does not end the line it is written in, which a quote can hide the rest of.
fn character(text: &str) -> Option<(char, usize)> {
    let count = match byte(text, 0)? {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    };
    let bytes: Vec<u8> = (0..count).map(|nth| byte(text, nth)).collect::<Option<_>>()?;
    let c = core::str::from_utf8(&bytes).ok()?.chars().next()?;
    Some((if c == '\n' { ' ' } else { c }, 3 * count))
}

/// The `nth` byte of those `text` starts with, each a `%` and two hexadecimal digits.
fn byte(text: &str, nth: usize) -> Option<u8> {
    let digits = text.get(3 * nth..3 * nth + 3)?.strip_prefix('%')?;
    // `from_str_radix` takes a sign as well.
    let hexadecimal = digits.chars().all(|c| c.is_ascii_hexdigit());
    hexadecimal.then(|| u8::from_str_radix(digits, 16).ok())?
}
