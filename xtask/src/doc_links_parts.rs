//! Which lines of a Markdown file are read together, and which are code, as GitHub has it: a fence ends where the quote
//! or the item that holds it does, and a line four columns in opens none (#2100).
//!
//! Not seen: a block of HTML, which is read as words, and so is a fence inside `<!-- -->`.

use std::borrow::Cow;

/// Lines that Markdown reads together: a paragraph, an item's words, a row or a heading.
pub(crate) struct Part {
    pub(crate) line: usize,
    /// Without the marks of the quotes and items it is in.
    pub(crate) text: String,
    pub(crate) is_heading: bool,
}

/// What holds a line.
enum Holder {
    Quote,
    /// An item or a footnote, whose lines begin this many columns in.
    Item(usize),
}

/// The parts of `text`, without its blocks of code.
pub(crate) fn parts(text: &str) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    let mut holders: Vec<Holder> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    // Whether the last part is a paragraph that the next line can go on with.
    let mut open = false;
    for (at, line) in text.lines().enumerate() {
        let line = without_tabs(line);
        let mut rest: &str = &line;
        let mut held = 0;
        while let Some(inside) = holders.get(held).and_then(|holder| inside(rest, holder)) {
            (rest, held) = (inside, held + 1);
        }
        let mut is_new = held < holders.len();
        if let Some(opened) = fence.filter(|_| !is_new) {
            if closes(rest, opened) {
                fence = None;
            }
            continue;
        }
        fence = None;
        let mut begun = Vec::new();
        while let Some((holder, inside)) = begins(rest, open && !is_new) {
            begun.push(holder);
            (rest, is_new) = (inside, true);
        }
        let words = rest.trim_start_matches(' ');
        let is_far_in = rest.len() - words.len() >= 4;
        let near = if is_far_in { "" } else { words };
        let (opened, heading, is_rule) = (opens_fence(near), heading(near), is_rule(near));
        let is_block = words.is_empty() || opened.is_some() || heading.is_some() || is_rule;
        // A paragraph goes on in a line that leaves out the marks of what holds it.
        let goes_on = open && begun.is_empty() && !is_block;
        if !goes_on {
            holders.truncate(held);
            holders.extend(begun);
        }
        if open && !is_new && is_underline(near) {
            if let Some(last) = parts.last_mut() {
                last.is_heading = true;
            }
            open = false;
            continue;
        }
        if opened.is_some() || words.is_empty() || is_rule || (is_far_in && !goes_on) {
            (fence, open) = (opened, false);
            continue;
        }
        match parts.last_mut().filter(|_| goes_on && !near.starts_with('|')) {
            Some(last) => {
                last.text.push('\n');
                last.text.push_str(rest);
            }
            None => {
                let text = heading.unwrap_or(rest).to_owned();
                parts.push(Part { line: at + 1, text, is_heading: heading.is_some() });
            }
        }
        open = heading.is_none();
    }
    parts
}

/// `line` with each tab as the spaces up to the next fourth column.
fn without_tabs(line: &str) -> Cow<'_, str> {
    if !line.contains('\t') {
        return Cow::Borrowed(line);
    }
    let (mut said, mut column) = (String::with_capacity(line.len() + 8), 0);
    for c in line.chars() {
        let wide = if c == '\t' { 4 - column % 4 } else { 1 };
        said.extend(std::iter::repeat_n(if c == '\t' { ' ' } else { c }, wide));
        column += wide;
    }
    Cow::Owned(said)
}

/// What `line` says inside `holder`. None when it is outside it.
fn inside<'a>(line: &'a str, holder: &Holder) -> Option<&'a str> {
    let words = line.trim_start_matches(' ');
    let indent = line.len() - words.len();
    match holder {
        Holder::Quote => quoted(words).filter(|_| indent < 4),
        Holder::Item(_) if words.is_empty() => Some(""),
        Holder::Item(columns) => line.get(*columns..).filter(|_| indent >= *columns),
    }
}

fn quoted(words: &str) -> Option<&str> {
    words.strip_prefix('>').map(|inside| inside.strip_prefix(' ').unwrap_or(inside))
}

/// The quote, the footnote or the item that `line` begins, and what it says inside. Inside a paragraph only an item with
/// words begins, and of those with a number the first.
fn begins(line: &str, in_paragraph: bool) -> Option<(Holder, &str)> {
    let words = line.trim_start_matches(' ');
    let indent = line.len() - words.len();
    if indent >= 4 || is_rule(words) {
        return None;
    }
    if let Some(inside) = quoted(words) {
        return Some((Holder::Quote, inside));
    }
    if let Some(inside) = footnote(words) {
        // However far in its mark stands.
        return Some((Holder::Item(4), inside));
    }
    let digits = words.len() - words.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after = match digits {
        0 => words.strip_prefix(['-', '*', '+'])?,
        1..=9 => words.get(digits..)?.strip_prefix(['.', ')'])?,
        _ => return None,
    };
    let said = after.trim_start_matches(' ');
    let gap = after.len() - said.len();
    let is_first = digits == 0 || words.get(..digits).and_then(|number| number.parse().ok()) == Some(1);
    if (gap == 0 && !said.is_empty()) || (in_paragraph && (said.is_empty() || !is_first)) {
        return None;
    }
    // Further in than that, its words are a block of code.
    let gap = if said.is_empty() || gap > 4 { 1 } else { gap };
    Some((Holder::Item(indent + words.len() - after.len() + gap), after.get(gap..).unwrap_or_default()))
}

/// What the footnote that `words` begin says: `[^name]: words`.
fn footnote(words: &str) -> Option<&str> {
    let (name, said) = words.strip_prefix("[^")?.split_once("]:")?;
    let is_name = !name.is_empty() && !name.contains([' ', ']']);
    is_name.then_some(said.trim_start_matches(' '))
}

/// Whether `words` are a line drawn across the page.
fn is_rule(words: &str) -> bool {
    ['-', '*', '_'].into_iter().any(|mark| {
        words.starts_with(mark)
            && words.chars().all(|c| c == mark || c == ' ')
            && words.matches(mark).count() >= 3
    })
}

/// Whether `words`, under a paragraph, make a heading of it.
fn is_underline(words: &str) -> bool {
    let marks = words.trim_end();
    !marks.is_empty() && ["=", "-"].iter().any(|mark| marks.trim_start_matches(mark).is_empty())
}

/// The mark that opens a fenced block at the start of `words`, and how many of it.
fn opens_fence(words: &str) -> Option<(char, usize)> {
    ['`', '~'].into_iter().find_map(|mark| {
        let rest = words.trim_start_matches(mark);
        let marks = words.len() - rest.len();
        (marks >= 3 && !(mark == '`' && rest.contains('`'))).then_some((mark, marks))
    })
}

/// Whether `line` closes the fenced block that so many of `mark` opened.
fn closes(line: &str, (mark, marks): (char, usize)) -> bool {
    let words = line.trim_start_matches(' ');
    let rest = words.trim_start_matches(mark);
    line.len() - words.len() < 4 && words.len() - rest.len() >= marks && rest.trim().is_empty()
}

/// The words of the heading `line` is.
fn heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    let is_one = (1..=6).contains(&(line.len() - rest.len())) && (rest.is_empty() || rest.starts_with(' '));
    let words = rest.trim();
    let open = words.trim_end_matches('#');
    is_one.then_some(if open.is_empty() || open.ends_with(' ') { open.trim_end() } else { words })
}
