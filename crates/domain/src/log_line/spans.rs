//! Where in a text there is something to replace, and the text with a word in its place.

use super::cleaned::QUOTED;

/// Where something to replace starts and ends.
pub(super) type Span = (usize, usize);

/// What to replace, and the word for it.
pub(super) type Found = (Span, &'static str);

/// Each span `next` finds from a place on, with the `word` for it. An `'s` after one goes with it, or its quote, which
/// then follows a bracket, would read as one that opens. What comes after that quote is looked at all the same: it can be
/// the start of the next one.
pub(super) fn spans(
    text: &str,
    word: &'static str,
    next: impl Fn(&str, usize) -> Option<Span>,
) -> Vec<Found> {
    let mut found = Vec::new();
    let mut from = 0;
    // How far the `'s` found last goes. It is read once, not again for each span in it.
    let mut owned = 0;
    while let Some((start, end)) = next(text, from).filter(|(_, end)| *end > from) {
        let rest = part(text, end, text.len());
        if word != QUOTED && end >= owned && rest.starts_with('\'') {
            owned = end + length_of(rest, |c| c == '\'' || c.is_alphanumeric());
        }
        found.push(((start, end.max(owned)), word));
        from = end;
    }
    found
}

/// `text` with each span replaced by its word. Those that overlap go as one, under the word of the one that starts first,
/// or of the one named first when they start together.
pub(super) fn without(text: &str, mut found: Vec<Found>) -> String {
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
pub(super) fn length_of(text: &str, of: impl Fn(char) -> bool) -> usize {
    text.find(|c| !of(c)).unwrap_or(text.len())
}

/// The first run of characters `of` takes, from `from` on, in which `judge` finds something: it is given where the run
/// starts and the run.
pub(super) fn in_runs(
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
