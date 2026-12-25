//! A style sheet read once, into characters that each know what CSS takes them for (`read`), for every gate that judges
//! one: `astro_css`, `css_layers` and `font_letters`. Everything after works on those, so nothing in any of them has a
//! rule of its own for a quote, a comment or a backslash.

use std::iter::Peekable;
use std::str::Chars;

/// A character of a sheet: as it is written, and as CSS reads it. What a string, a bare `url(...)` or a backslash holds
/// is an `x`, a letter of some name, so no bracket, comma or quote in one is taken for the sheet's own.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Char {
    pub(crate) line: usize,
    pub(crate) written: char,
    pub(crate) read: char,
}

/// Where the reader is, when not among the sheet's own marks.
#[derive(Debug, Clone, Copy, PartialEq)]
enum In {
    Sheet,
    /// In a string that this quote ends.
    Quotes(char),
    /// In a `url(` with no quote, where even `/*` is part of the address.
    Url,
}

/// The sheet without its comments, which stand for nothing, not even a space.
pub(crate) fn read(sheet: &str) -> Vec<Char> {
    let sheet = sheet.replace("\r\n", "\n");
    let mut chars = sheet.chars().peekable();
    let mut all: Vec<Char> = Vec::new();
    let (mut line, mut within) = (1, In::Sheet);
    while let Some(written) = chars.next() {
        let mut read = 'x';
        match (within, written) {
            (_, '\\') => {
                all.push(Char { line, written, read });
                for written in escaped(&mut chars) {
                    all.push(Char { line, written, read });
                    line += usize::from(written == '\n');
                }
                continue;
            }
            (In::Quotes(quote), _) if written == quote => (within, read) = (In::Sheet, written),
            // A string ends with its line, though its quote was forgotten.
            (In::Quotes(_), '\n') | (In::Url, ')') => (within, read) = (In::Sheet, written),
            (In::Quotes(_) | In::Url, _) => {}
            (In::Sheet, '"' | '\'') => (within, read) = (In::Quotes(written), written),
            (In::Sheet, '/') if chars.peek() == Some(&'*') => {
                line += comment(&mut chars);
                continue;
            }
            (In::Sheet, _) => {
                read = written;
                let quoted =
                    || chars.clone().find(|c| !c.is_whitespace()).is_some_and(|c| matches!(c, '"' | '\''));
                if written == '(' && names_a_url(&all) && !quoted() {
                    within = In::Url;
                }
            }
        }
        all.push(Char { line, written, read });
        line += usize::from(written == '\n');
    }
    all
}

/// What a backslash takes with it: a character, or the number of one in hex with the space that ends it.
fn escaped(chars: &mut Peekable<Chars<'_>>) -> Vec<char> {
    let mut taken = Vec::new();
    while taken.len() < 6
        && let Some(digit) = chars.next_if(char::is_ascii_hexdigit)
    {
        taken.push(digit);
    }
    let last = if taken.is_empty() { chars.next() } else { chars.next_if(|c| c.is_whitespace()) };
    taken.extend(last);
    taken
}

/// Reads to the end of a comment whose `/` has been read, and says how many lines it goes on for.
fn comment(chars: &mut Peekable<Chars<'_>>) -> usize {
    let (mut lines, mut before) = (0, ' ');
    // The first is the `*` that opens it, which does not close it too: `/*/` is still open.
    for c in chars.by_ref().skip(1) {
        lines += usize::from(c == '\n');
        if before == '*' && c == '/' {
            break;
        }
        before = c;
    }
    lines
}

/// Whether what was read last is the name `url`, and not the end of a longer one.
fn names_a_url(all: &[Char]) -> bool {
    let backwards: String = all.iter().rev().take(4).map(|c| c.read.to_ascii_lowercase()).collect();
    let longer = |before: &str| before.starts_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_');
    backwards.strip_prefix("lru").is_some_and(|before| !longer(before))
}

/// The sheet's parts, each with the `{`, `}` or `;` that ends it.
pub(crate) fn parts(sheet: &[Char]) -> impl Iterator<Item = &[Char]> {
    sheet.split_inclusive(|c| matches!(c.read, '{' | '}' | ';'))
}

/// Each rule's list of selectors, but for those in a block `into` keeps out of. It is asked of each block by the name of
/// its at-rule (`@media`), which for a rule's own is nothing.
pub(crate) fn rules(sheet: &[Char], into: impl Fn(&str) -> bool) -> Vec<&[Char]> {
    let mut found = Vec::new();
    // For each block open here, whether what is in it is looked at.
    let mut open: Vec<bool> = Vec::new();
    for part in parts(sheet) {
        let Some((end, named)) = part.split_last() else { continue };
        match end.read {
            '{' => {
                let at = at_rule(named);
                let looked = open.last().copied().unwrap_or(true);
                if looked && at.is_empty() {
                    found.push(named);
                }
                open.push(looked && into(&at));
            }
            '}' => {
                open.pop();
            }
            _ => {}
        }
    }
    found
}

/// `@layer` of `@layer base`, and of a selector nothing.
pub(crate) fn at_rule(part: &[Char]) -> String {
    let named = part.iter().map(|c| c.read.to_ascii_lowercase()).skip_while(|c| c.is_whitespace());
    let word: String = named.take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '-')).collect();
    if word.starts_with('@') { word } else { String::new() }
}

/// `part` cut wherever `at` says, but for what brackets hold.
pub(crate) fn apart(part: &[Char], at: impl Fn(char) -> bool) -> impl Iterator<Item = &[Char]> {
    let mut depth = 0usize;
    part.split(move |c| {
        match c.read {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && at(c.read)
    })
}

/// What is before the first bracket of `part`, in it and after it; nothing where there is none.
pub(crate) fn bracketed(part: &[Char]) -> Option<(&[Char], &[Char], &[Char])> {
    let open = part.iter().position(|c| matches!(c.read, '(' | '['))?;
    let mut depth = 0usize;
    let closes = part.iter().skip(open).position(|c| {
        match c.read {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0
    });
    let close = closes.map_or(part.len(), |held| open + held);
    Some((part.get(..open)?, part.get(open + 1..close)?, part.get(close + 1..).unwrap_or_default()))
}

pub(crate) fn line_of(part: &[Char]) -> usize {
    part.iter().find(|c| !c.read.is_whitespace()).map_or(0, |c| c.line)
}

pub(crate) fn written(part: &[Char]) -> String {
    let all: String = part.iter().map(|c| c.written).collect();
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}
