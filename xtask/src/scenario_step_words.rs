//! The words a step is written with, and the pattern that finds them, as cucumber and playwright-bdd read them.

use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Words {
    pub(super) written: String,
    pub(super) pattern: String,
}

impl Words {
    fn exact(written: String) -> Self {
        Self { pattern: format!("^{}$", regex_lite::escape(&written)), written }
    }

    fn expression(written: String) -> Option<Self> {
        Some(Self { pattern: expression(&written)?, written })
    }
}

/// What stands in `#[given(...)]`: `"words"`, `expr = "words"` or `regex = r"words"`.
pub(super) fn rust_words(from: &str) -> Option<Words> {
    let from = from.trim_start();
    let named = |name: &str| from.strip_prefix(name)?.trim_start().strip_prefix('=').map(str::trim_start);
    let (words, rest) = if let Some(from) = named("expr") {
        let (written, rest) = rust_text(from)?;
        (Words::expression(written)?, rest)
    } else if let Some(from) = named("regex") {
        let (written, rest) = rust_text(from)?;
        (Words { pattern: written.clone(), written }, rest)
    } else {
        let (written, rest) = rust_text(from)?;
        (Words::exact(written), rest)
    };
    rest.trim_start().starts_with([')', ',']).then_some(words)
}

/// The text `from` begins with, and what comes after it.
fn rust_text(from: &str) -> Option<(String, &str)> {
    let Some(raw) = from.strip_prefix('r') else { return quoted(from.strip_prefix('"')?, '"') };
    let inside = raw.trim_start_matches('#');
    let hashes = raw.len() - inside.len();
    let (text, rest) = inside.strip_prefix('"')?.split_once(&format!("\"{}", "#".repeat(hashes)))?;
    Some((text.to_owned(), rest))
}

/// What stands in `Given(...)`: `"words"`, `/words/`, or `` `words` `` with constants of its file in them.
pub(super) fn typescript_words(from: &str, constants: &BTreeMap<&str, String>) -> Option<Words> {
    let from = from.trim_start();
    let quote = from.chars().next()?;
    let inside = from.get(quote.len_utf8()..)?;
    let (words, rest) = match quote {
        '"' | '\'' => {
            let (written, rest) = quoted(inside, quote)?;
            (Words::expression(written)?, rest)
        }
        '`' => {
            let (mut written, rest) = quoted(inside, quote)?;
            for (name, text) in constants {
                written = written.replace(&format!("${{{name}}}"), text);
            }
            if written.contains("${") {
                return None;
            }
            (Words::expression(written)?, rest)
        }
        '/' => {
            let (written, rest) = until(inside, '/')?;
            let (flags, _) = rest.split_once(',')?;
            let pattern = match flags {
                "" => written.to_owned(),
                "i" => format!("(?i){written}"),
                _ => return None,
            };
            (Words { pattern, written: written.to_owned() }, rest.get(flags.len()..)?)
        }
        _ => return None,
    };
    rest.trim_start().starts_with(',').then_some(words)
}

/// The texts a file gives a name at its top.
pub(super) fn constants(text: &str) -> BTreeMap<&str, String> {
    let at_the_top = text.split_inclusive('\n').scan(0, |at, line| {
        let begins = *at;
        *at += line.len();
        Some(text.get(begins..).unwrap_or_default())
    });
    let named = at_the_top.filter_map(|from| {
        let (name, value) = from.strip_prefix("const ")?.split_once(" =")?;
        Some((name, quoted(value.trim_start().strip_prefix('"')?, '"')?.0))
    });
    named.collect()
}

/// What comes before the first `end` with no `\` before it, as it is written, and what comes after.
fn until(from: &str, end: char) -> Option<(&str, &str)> {
    let mut escaped = false;
    let at = from.find(|c| {
        let ends = c == end && !escaped;
        escaped = c == '\\' && !escaped;
        ends
    })?;
    Some((from.get(..at)?, from.get(at + end.len_utf8()..)?))
}

/// The text up to its closing quote, as the program has it, and what comes after; nothing when it holds an escape not
/// known here.
fn quoted(from: &str, quote: char) -> Option<(String, &str)> {
    let (written, rest) = until(from, quote)?;
    let mut text = String::new();
    let mut chars = written.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next()? {
            c @ ('\\' | '"' | '\'' | '`') => text.push(c),
            'n' => text.push('\n'),
            // The text goes on where the next line begins.
            '\n' => while chars.next_if(|c| c.is_whitespace()).is_some() {},
            _ => return None,
        }
    }
    Some((text, rest))
}

/// The pattern of a cucumber expression: `{string}`, `{int}` and `{word}`, `(s)` that may be left out, `is/are` of
/// which one stands there, and `\` before what is none of these. Nothing for a parameter not known here.
fn expression(written: &str) -> Option<String> {
    let mut pattern = String::from("^");
    let (mut word, mut either) = (String::new(), false);
    let mut chars = written.chars();
    loop {
        let c = chars.next();
        match c {
            None | Some(' ') => {
                pattern.push_str(&if either { format!("(?:{word})") } else { word });
                (word, either) = (String::new(), false);
                let Some(space) = c else { break };
                pattern.push(space);
            }
            Some('\\') => word.push_str(&regex_lite::escape(&chars.next()?.to_string())),
            Some('/') => {
                either = true;
                word.push('|');
            }
            Some('(') => word.push_str("(?:"),
            Some(')') => word.push_str(")?"),
            Some('{') => {
                let name: String = chars.by_ref().take_while(|c| *c != '}').collect();
                word.push_str(match name.as_str() {
                    "string" => r#"(?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')"#,
                    "int" => r"-?\d+",
                    "word" => r"\S+",
                    _ => return None,
                });
            }
            Some(c) => word.push_str(&regex_lite::escape(&c.to_string())),
        }
    }
    pattern.push('$');
    Some(pattern)
}
