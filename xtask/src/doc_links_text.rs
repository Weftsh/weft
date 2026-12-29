//! A Markdown file's text as the parser must be given it to read what GitHub does: where the two part, the text is written
//! in a way that both read alike. Found by reading random texts with `cmark-gfm`, GitHub's own parser, beside it (#2141).

/// Stands for a character that makes something for the parser, and nothing for GitHub.
pub(super) const HIDDEN: char = '\u{1}';

/// `text`, which has no tabs, as long as it was, so that each place in it stays right.
pub(super) fn prepared(text: &str) -> String {
    with_items_held_open(&without_small_declarations(&without_spaced_footnotes(text)))
}

/// `text`, as long as it was, with `<!doctype` as no HTML: GitHub takes only a capital behind `<!`, and the parser any letter.
fn without_small_declarations(text: &str) -> String {
    let mut parts = text.split("<!");
    let mut said = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        said.push('<');
        said.push(if part.starts_with(|c: char| c.is_ascii_lowercase()) { HIDDEN } else { '!' });
        said.push_str(part);
    }
    said
}

/// `text`, as long as it was, with `[^a b]:` as no footnote: GitHub takes no space in the name of one, and the parser does.
fn without_spaced_footnotes(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("[^") {
        let name = after.split_once(']').filter(|(_, behind)| behind.starts_with(':')).map(|(name, _)| name);
        let is_spaced = name.is_some_and(|name| name.contains([' ', '\t']));
        said.push_str(before);
        said.push('[');
        said.push(if is_spaced { HIDDEN } else { '^' });
        rest = after;
    }
    said + rest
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

/// `text`, as long as it was, with a line of spaces under an empty item as a part of the item's own line, when it reaches
/// as far in as the item's words would. GitHub keeps the item open there, and the parser ends it.
fn with_items_held_open(text: &str) -> String {
    let mut said = String::with_capacity(text.len());
    // What a line begins with that stands in the empty item above it.
    let mut inside: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let words = line.trim_end();
        let spaces = inside.as_ref().and_then(|inside| line.strip_prefix(inside.as_str()));
        if spaces.is_some_and(|spaces| spaces.trim().is_empty()) {
            let kept = said.trim_end_matches(['\r', '\n']).len();
            let blank = said.len() - kept + line.trim_end_matches(['\r', '\n']).len();
            said.truncate(kept);
            said.extend(std::iter::repeat_n(' ', blank));
            said.push_str(line.trim_start_matches([' ', '>']));
            continue;
        }
        said.push_str(line);
        let only_marks = words.chars().all(|c| c.is_ascii_digit() || " >-+*.)".contains(c));
        let is_empty_item = only_marks && words.ends_with(['-', '+', '*', '.', ')']);
        inside = is_empty_item.then(|| {
            let quoted = words.replace("> ", ">").replace('>', "> ");
            quoted.chars().map(|c| if c == '>' { '>' } else { ' ' }).chain([' ']).collect()
        });
    }
    said
}
