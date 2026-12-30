//! What of a whole script is code, and what is only text: in quotes, in a `${...}`, in a here-document. The checks beside
//! this one look for words and brackets, and each took some for syntax that are none (#2424). `shell_commands.rs` splits
//! one line into its commands; here a quote may go on over lines, and every place in the text stays where it was.
//!
//! What a quoted text runs in a `$(...)` is code, and so is what `sh -c`, `eval` and `trap` are given in quotes. Another
//! command line in quotes (`ssh host '...'`) passes for text. The `)` of a `case` in a `$(...)` passes for its end.

/// What was opened and is not closed yet.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    /// `'...'`.
    Single,
    /// `$'...'`, in which a `\` counts.
    Escaping,
    Double,
    /// `"..."` or `'...'` that a shell is given to run.
    Run(char),
    /// `${...}`.
    Braces,
    /// `(...)` and `$(...)`.
    Brackets,
    /// `((...))`, in which `<<` begins no here-document. Each of its two brackets is one.
    Sum,
    Backticks,
}

/// `text` with `_` for all that is only text in quotes or in a `${...}`, for who looks for `name` in it: nothing when it is
/// not there at all, which spares the reading. A here-document stays, as it may be a script.
pub(super) fn code(text: &str, name: &str) -> String {
    if text.contains(name) { read(text).0 } else { String::new() }
}

/// `text` with each quoted text and each `${...}` made one word, by a `_` for whatever would end it, and for all of a
/// here-document.
pub(super) fn words(text: &str) -> String {
    read(text).1
}

fn read(text: &str) -> (String, String) {
    let (mut code, mut words) = (String::with_capacity(text.len()), String::with_capacity(text.len()));
    let mut open = Vec::new();
    let mut documents = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let in_a_word = in_a_word(&open);
        let before = text.get(..text.len() - rest.len()).unwrap_or_default();
        let (long, is_text) = step(before, rest, &mut open);
        let (taken, after) = rest.split_at_checked(long).unwrap_or((rest, ""));
        rest = after;
        blank(&mut code, taken, |c| is_text && c != '\n');
        let in_a_word = in_a_word && self::in_a_word(&open);
        blank(&mut words, taken, |c| in_a_word && "()'\"`\\;&|<> \t\r\n".contains(c));
        if is_text || matches!(open.last(), Some(Open::Sum | Open::Run(_))) {
            continue;
        }
        if taken == "<<" {
            documents.push(rest);
        } else if taken == "\n" {
            for document in documents.drain(..) {
                let (body, after) = rest.split_at_checked(document_end(document, rest)).unwrap_or((rest, ""));
                code.push_str(body);
                blank(&mut words, body, |c| c != '\n');
                rest = after;
            }
        }
    }
    (code, words)
}

/// Puts `taken` at the end of `out`, with as many `_` as it is long for each character that `blanks`.
fn blank(out: &mut String, taken: &str, blanks: impl Fn(char) -> bool) {
    for c in taken.chars() {
        if blanks(c) {
            out.extend(std::iter::repeat_n('_', c.len_utf8()));
        } else {
            out.push(c);
        }
    }
}

/// Whether what comes next is part of a word whatever it is.
fn in_a_word(open: &[Open]) -> bool {
    open.iter().any(|open| !matches!(open, Open::Brackets | Open::Sum | Open::Backticks))
}

/// How much of `rest` to take at once, and whether it is only text. What it opens or closes is noted in `open`.
fn step(before: &str, rest: &str, open: &mut Vec<Open>) -> (usize, bool) {
    let c = rest.chars().next().unwrap_or_default();
    let long = c.len_utf8();
    let now = open.last().copied();
    let is_text = matches!(now, Some(Open::Single | Open::Escaping | Open::Double | Open::Braces));
    // These open and close nothing.
    let plain = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != ' ').unwrap_or(rest.len());
    if plain > 0 {
        return (plain, is_text);
    }
    let closes = match now {
        Some(Open::Single | Open::Escaping) => c == '\'',
        Some(Open::Double) => c == '"',
        Some(Open::Run(quote)) => c == quote,
        Some(Open::Braces) => c == '}',
        Some(Open::Brackets | Open::Sum) => c == ')',
        Some(Open::Backticks) => c == '`',
        None => false,
    };
    if closes {
        open.pop();
        return (long, false);
    }
    if c == '\\' && !matches!(now, Some(Open::Single | Open::Run('\''))) {
        return (long + rest.chars().nth(1).map_or(0, char::len_utf8), is_text);
    }
    if matches!(now, Some(Open::Single | Open::Escaping | Open::Run('\''))) {
        return (long, is_text);
    }
    // In double quotes a `'` is one like any other, and in a `${...}` there too.
    let outer = open.iter().rev().find(|open| **open != Open::Braces);
    let in_double = matches!(outer, Some(Open::Double | Open::Run(_)));
    let (opens, long) = match c {
        '$' if rest.starts_with("$((") => (Open::Sum, 3),
        '$' if rest.starts_with("$(") => (Open::Brackets, 2),
        '$' if rest.starts_with("${") => (Open::Braces, 2),
        '$' if rest.starts_with("$'") && !in_double => (Open::Escaping, 2),
        '`' => (Open::Backticks, 1),
        '"' | '\'' if !is_text && !in_double && is_run(before) => (Open::Run(c), 1),
        '"' => (Open::Double, 1),
        '\'' if !in_double => (Open::Single, 1),
        '(' if !is_text && !in_double && (rest.starts_with("((") || now == Some(Open::Sum)) => {
            open.push(Open::Sum);
            return (1, false);
        }
        '(' if !is_text && !in_double => (Open::Brackets, 1),
        '<' if !is_text && rest.starts_with("<<<") => return (3, false),
        '<' if !is_text && rest.starts_with("<<") => return (2, false),
        _ => return (long, is_text),
    };
    open.push(opens);
    if long == 3 {
        open.push(opens);
    }
    (long, false)
}

/// Whether a shell runs the quoted text that comes after `before`.
fn is_run(before: &str) -> bool {
    let line = before.rsplit(['\n', ';', '&', '|', '(', '`']).next().unwrap_or_default();
    if !line.ends_with([' ', '\t']) {
        return false;
    }
    let mut words = line.split_whitespace().rev();
    match words.next() {
        Some("eval" | "trap") => true,
        Some(option) if option.starts_with('-') && option.ends_with('c') => words
            .filter_map(|word| word.rsplit('/').next())
            .any(|shell| ["sh", "bash", "dash", "zsh"].contains(&shell)),
        _ => false,
    }
}

/// Where in `rest` the here-document ends whose `<<` stood before `from`: at its start when nothing ends it, as then it is
/// none that can be read.
fn document_end(from: &str, rest: &str) -> usize {
    let (from, tabs) = from.strip_prefix('-').map_or((from, false), |from| (from, true));
    let (mut end, mut quote) = (String::new(), None);
    for c in from.trim_start_matches([' ', '\t']).chars() {
        match c {
            _ if quote == Some(c) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(c),
            '\\' if quote.is_none() => {}
            _ if c == '\n' || quote.is_none() && " \t\r;|&()<>`".contains(c) => break,
            _ => end.push(c),
        }
    }
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        let line = line.trim_end_matches('\n');
        if !end.is_empty() && end == if tabs { line.trim_start_matches('\t') } else { line } {
            return at;
        }
    }
    0
}

#[cfg(test)]
#[path = "tools_lib_quotes_tests.rs"]
mod tests;
