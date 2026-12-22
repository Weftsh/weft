//! Where a package styles its pages with Tailwind, no style sheet of its has an element's rule outside a cascade
//! layer. Tailwind keeps its utilities in one, and a rule in no layer beats every rule in one, whatever either names:
//! a `button { background: transparent }` once took the look of every button, checkbox and radio in the dashboard, and
//! no test failed (#55). A rule for a class of its own reaches only what carries it, so it may stand anywhere.
//!
//! A sheet is read once, into characters that each know what CSS takes them for (`read`). Everything after works on
//! those, so nothing here has a rule of its own for a quote, a comment or a backslash.

use std::iter::Peekable;
use std::path::Path;
use std::str::Chars;

/// What may stand outside a layer though it names no class: the page itself.
const THE_PAGE: [&str; 2] = [":root", "body"];

pub(crate) fn violations(root: &Path, files: &[String]) -> Vec<String> {
    let sheets: Vec<(&str, String)> = files
        .iter()
        .filter(|file| file.starts_with("web/") && file.ends_with(".css"))
        .filter_map(|file| Some((file.as_str(), std::fs::read_to_string(root.join(file)).ok()?)))
        .collect();
    let with_tailwind: Vec<&str> =
        sheets.iter().filter(|(_, sheet)| imports_tailwind(sheet)).map(|(file, _)| package(file)).collect();
    let mut found = Vec::new();
    for (file, sheet) in sheets.iter().filter(|(file, _)| with_tailwind.contains(&package(file))) {
        found.extend(outside_a_layer(sheet).into_iter().map(|(line, selector)| {
            format!(
                "{file}:{line}: `{selector}` in no layer beats every Tailwind utility on what it matches: put the rule in \
                 `@layer base {{ ... }}`, or give it a class of its own"
            )
        }));
    }
    found
}

/// `web/dashboard` of `web/dashboard/app/globals.css`: the sheets of a package style the same pages.
fn package(file: &str) -> &str {
    file.match_indices('/').nth(1).and_then(|(at, _)| file.get(..at)).unwrap_or(file)
}

fn imports_tailwind(sheet: &str) -> bool {
    let sheet = read(sheet);
    parts(&sheet).any(|part| at_rule(part) == "@import" && written(part).contains("tailwindcss"))
}

/// Each selector in no layer that names no class or id of its own, with its line.
fn outside_a_layer(sheet: &str) -> Vec<(usize, String)> {
    let sheet = read(sheet);
    let mut found = Vec::new();
    // For each block open here, whether what is in it is in no layer.
    let mut open: Vec<bool> = Vec::new();
    for part in parts(&sheet) {
        let Some((end, named)) = part.split_last() else { continue };
        match end.read {
            '{' => {
                let at = at_rule(named);
                let bare = open.last().copied().unwrap_or(true) && !shelters(&at);
                if bare && at.is_empty() {
                    let elements = apart(named, |c| c == ',').filter(|one| of_an_element(one));
                    found.extend(elements.map(|one| (line_of(one), written(one))));
                }
                open.push(bare);
            }
            '}' => {
                open.pop();
            }
            _ => {}
        }
    }
    found
}

/// Whether the blocks of an at-rule hold no rule in no layer: a layer's own, a utility's (Tailwind puts it in its
/// layer), and an animation's steps, which read like elements (`from`, `to`).
fn shelters(at_rule: &str) -> bool {
    matches!(at_rule, "@layer" | "@utility") || at_rule.ends_with("keyframes")
}

/// Whether what a selector matches in the end is any element of a kind (`button`, `.card a`, `[disabled]`, `*`), not
/// one that carries a class or id it names. `&` is the rule around it, judged there.
fn of_an_element(selector: &[Char]) -> bool {
    let compounds = apart(selector, |c| c.is_whitespace() || matches!(c, '>' | '+' | '~'));
    let Some(matched) = compounds.filter(|one| !one.is_empty()).last() else { return false };
    let (mut rest, mut own) = (matched, String::new());
    while let Some((before, held, after)) = bracketed(rest) {
        own.extend(before.iter().map(|c| c.read.to_ascii_lowercase()));
        // One of these has a class when each selector it may match has; what `:not` and `:has` name is another's.
        let one_of = own.ends_with(":is") || own.ends_with(":where");
        if one_of && !apart(held, |c| c == ',').any(of_an_element) {
            return false;
        }
        rest = after;
    }
    own.extend(rest.iter().map(|c| c.read.to_ascii_lowercase()));
    let page = THE_PAGE
        .iter()
        .any(|page| own.strip_prefix(page).is_some_and(|r| r.is_empty() || r.starts_with(':')));
    !page && !own.contains(['.', '#', '&'])
}

/// A character of a sheet: as it is written, and as CSS reads it. What a string, a bare `url(...)` or a backslash holds
/// is an `x` to CSS's own marks, a letter of some name, so no bracket, comma or quote in one is taken for the sheet's.
#[derive(Debug, Clone, Copy)]
struct Char {
    line: usize,
    written: char,
    read: char,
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
fn read(sheet: &str) -> Vec<Char> {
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
            (In::Quotes(quote), _) if written == quote => within = In::Sheet,
            // A string ends with its line, though its quote was forgotten.
            (In::Quotes(_), '\n') | (In::Url, ')') => (within, read) = (In::Sheet, written),
            (In::Quotes(_) | In::Url, _) => {}
            (In::Sheet, '"' | '\'') => within = In::Quotes(written),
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
fn parts(sheet: &[Char]) -> impl Iterator<Item = &[Char]> {
    sheet.split_inclusive(|c| matches!(c.read, '{' | '}' | ';'))
}

/// `@layer` of `@layer base`, and of a selector nothing.
fn at_rule(part: &[Char]) -> String {
    let named = part.iter().map(|c| c.read.to_ascii_lowercase()).skip_while(|c| c.is_whitespace());
    let word: String = named.take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '-')).collect();
    if word.starts_with('@') { word } else { String::new() }
}

/// `part` cut wherever `at` says, but for what brackets hold.
fn apart(part: &[Char], at: impl Fn(char) -> bool) -> impl Iterator<Item = &[Char]> {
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
fn bracketed(part: &[Char]) -> Option<(&[Char], &[Char], &[Char])> {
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

fn line_of(part: &[Char]) -> usize {
    part.iter().find(|c| !c.read.is_whitespace()).map_or(0, |c| c.line)
}

fn written(part: &[Char]) -> String {
    let all: String = part.iter().map(|c| c.written).collect();
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "css_layers_tests.rs"]
mod tests;
