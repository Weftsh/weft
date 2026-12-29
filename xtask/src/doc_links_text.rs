//! A Markdown file's text as the parser must be given it to read what GitHub does: where the two part, the text is written
//! in a way that both read alike. Found by reading random texts with `cmark-gfm`, GitHub's own parser, beside it (#2141).
//!
//! But for tabs, a character is only ever written over with another (`written_over`), so that each place the parser names
//! is the same place in the text it was made from. What is an item, a quote or code is asked of the parser, never read here.

use std::ops::Range;

use pulldown_cmark::{Event, OffsetIter, Options, Parser, Tag, TagEnd};

/// Stands for a character that makes something for the parser, and nothing for GitHub.
pub(super) const HIDDEN: char = '\u{1}';

/// The events of `text`, which is `prepared`.
///
/// Without `ENABLE_TASKLISTS`: with it the parser takes `- [x]` for an empty item where nothing stands behind the mark,
/// and GitHub takes the mark for words. Read as words, a mark hides no link.
pub(super) fn parsed(text: &str) -> OffsetIter<'_> {
    let github = Options::ENABLE_TABLES
        | Options::ENABLE_GFM
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH;
    Parser::new_ext(text, github).into_offset_iter()
}

/// `text`, which has no tabs, with each place in it where it was.
pub(super) fn prepared(text: &str) -> String {
    let text = written_over(text, HIDDEN, |at| {
        is_page_break(text, at) || is_small_declaration(text, at) || is_spaced_footnote(text, at)
    });
    with_items_held_open(text)
}

/// `text` with `with`, which is ASCII, for each ASCII character whose place `is_meant`: one byte for one byte.
fn written_over(text: &str, with: char, is_meant: impl Fn(usize) -> bool) -> String {
    let characters = text.char_indices();
    characters.map(|(at, c)| if c.is_ascii() && is_meant(at) { with } else { c }).collect()
}

/// Whether a form feed or a vertical tab is at `at`. A line of nothing else is empty to the parser, and has a word in it to
/// GitHub.
fn is_page_break(text: &str, at: usize) -> bool {
    text.get(at..).is_some_and(|rest| rest.starts_with(['\u{b}', '\u{c}']))
}

/// Whether the `!` of `<!doctype` is at `at`. GitHub takes only a capital behind `<!` for HTML, and the parser any letter.
fn is_small_declaration(text: &str, at: usize) -> bool {
    let Some((before, rest)) = text.split_at_checked(at) else { return false };
    let named = rest.strip_prefix('!').filter(|_| before.ends_with('<'));
    named.is_some_and(|name| name.starts_with(|c: char| c.is_ascii_lowercase()))
}

/// Whether the `^` of `[^a b]:` is at `at`. GitHub takes no space in the name of a footnote, and the parser does.
fn is_spaced_footnote(text: &str, at: usize) -> bool {
    let Some((before, rest)) = text.split_at_checked(at) else { return false };
    let behind = rest.strip_prefix('^').filter(|_| before.ends_with('['));
    let name = behind.and_then(|behind| behind.split_once(']')).filter(|(_, after)| after.starts_with(':'));
    name.is_some_and(|(name, _)| name.contains(' '))
}

/// `text` with each tab as the spaces it stands for, as the parser miscounts one before a `>` or behind a mark. Its lines
/// stay the same.
pub(super) fn without_tabs(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    let mut column = 0;
    for c in text.chars() {
        let wide = if c == '\t' { 4 - column % 4 } else { 1 };
        if c == '\t' {
            said.extend(std::iter::repeat_n(' ', wide));
        } else {
            said.push(c);
        }
        column = if c == '\n' { 0 } else { column + wide };
    }
    said
}

/// `text` with the lines of spaces under an empty item as a part of the item's own line, when they reach as far in as the
/// item's words would. GitHub keeps the item open there, and the parser ends it.
fn with_items_held_open(mut text: String) -> String {
    let mut from = 0;
    // One at a time, as what an item holds decides what is an item below it.
    while let Some((item, spaces)) = held_open(&text, from) {
        text = written_over(&text, ' ', |at| spaces.contains(&at));
        from = item + 1;
    }
    text
}

/// The first empty item at `from` or behind it that has such lines: its place, and all from its mark to their end.
fn held_open(text: &str, from: usize) -> Option<(usize, Range<usize>)> {
    let mut begun = None;
    for (event, place) in parsed(text) {
        if let (Event::End(TagEnd::Item), Some(item)) = (&event, begun)
            && let Some(spaces) = spaces_under(text, item)
        {
            return Some((item, spaces));
        }
        begun = matches!(event, Event::Start(Tag::Item)).then_some(place.start).filter(|item| *item >= from);
    }
    None
}

/// From behind the mark of the empty item at `item` to the end of the last line of spaces that it holds.
fn spaces_under(text: &str, item: usize) -> Option<Range<usize>> {
    let (before, rest) = text.split_at_checked(item)?;
    let mut lines = rest.split_inclusive('\n');
    let first = lines.next()?;
    let mark = first.trim_end_matches([' ', '\r', '\n']);
    // `- [name]: target` is no event either, and is not empty.
    if !mark.chars().all(|c| c.is_ascii_digit() || " -+*.)".contains(c)) {
        return None;
    }
    let line = before.rfind('\n').map_or(0, |end| end + 1);
    let marks = text.get(line..item + mark.len())?.replace("> ", ">").replace('>', "> ");
    // What a line begins with that stands in the item.
    let inside: String = marks.chars().map(|c| if c == '>' { '>' } else { ' ' }).chain([' ']).collect();
    let mut place = item + first.len();
    let mut end = None;
    for line in lines {
        let spaces = line.trim_end_matches(['\r', '\n']);
        if !spaces.strip_prefix(&inside).is_some_and(|more| more.bytes().all(|b| b == b' ')) {
            break;
        }
        end = Some(place + spaces.len());
        place += line.len();
    }
    end.map(|end| item + mark.len()..end)
}
