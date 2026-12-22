//! What the static gates read of TypeScript, SQL and `#`-commented files (YAML, TOML, shell) once their comments are
//! gone, as `scan_rust.rs` is for Rust. One reader a language: a gate that cut a line at the first `//` itself took
//! the rest of `"https://weft.sh"` for a comment, and passed whatever stood after it on that line.
//!
//! Each keeps every newline, so a line keeps its number, and every string as it was written. Where a file is not
//! clear, text is kept rather than dropped: a gate then says too much, which somebody sees, never too little.

/// How a language writes its comments and its strings.
struct Marks {
    line: &'static str,
    block: Option<Block>,
    /// Each character that opens and closes a string, and what may stand in one.
    quotes: &'static [Quote],
    /// Whether a comment starts only after a space or at the start of a line, as `#` does.
    apart: bool,
    /// Whether a backslash takes the next character with it outside strings, as in a regular expression.
    escapes: bool,
}

struct Block {
    nests: bool,
}

struct Quote {
    mark: char,
    escapes: bool,
    /// Whether it may run over the end of a line. One that may not ends there, so an apostrophe in prose costs a line.
    spans: bool,
}

const TYPESCRIPT: Marks = Marks {
    line: "//",
    block: Some(Block { nests: false }),
    quotes: &[
        Quote { mark: '"', escapes: true, spans: false },
        Quote { mark: '\'', escapes: true, spans: false },
        Quote { mark: '`', escapes: true, spans: true },
    ],
    apart: false,
    escapes: true,
};

/// Postgres's: block comments nest, and a doubled quote closes a string and opens the next, which comes to the same.
const SQL: Marks = Marks {
    line: "--",
    block: Some(Block { nests: true }),
    quotes: &[
        Quote { mark: '\'', escapes: false, spans: true },
        Quote { mark: '"', escapes: false, spans: true },
    ],
    apart: false,
    escapes: false,
};

const HASH: Marks = Marks {
    line: "#",
    block: None,
    quotes: &[
        Quote { mark: '"', escapes: true, spans: false },
        Quote { mark: '\'', escapes: false, spans: false },
    ],
    apart: true,
    escapes: false,
};

/// TypeScript, TSX or JavaScript without its `//` and `/* … */` comments. The `//` of an address in a page's own text
/// (`https://`) is none.
pub(crate) fn strip_ts_comments(text: &str) -> String {
    strip(text, &TYPESCRIPT)
}

/// SQL without its `--` and nested `/* … */` comments.
pub(crate) fn strip_sql_comments(text: &str) -> String {
    strip(text, &SQL)
}

/// YAML, TOML or shell without its `#` comments.
pub(crate) fn strip_hash_comments(text: &str) -> String {
    strip(text, &HASH)
}

fn strip(text: &str, marks: &Marks) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = '\n';
    while let Some(c) = rest.chars().next() {
        let kept = if rest.starts_with(marks.line) && opens_a_comment(before, marks) {
            rest = rest.find('\n').and_then(|end| rest.get(end..)).unwrap_or_default();
            continue;
        } else if let Some(end) = marks.block.as_ref().and_then(|block| block_end(rest, block)) {
            let gone = rest.get(..end).unwrap_or_default();
            // What stood either side of it stays apart.
            out.push(' ');
            out.extend(gone.chars().filter(|c| *c == '\n'));
            before = ' ';
            rest = rest.get(end..).unwrap_or_default();
            continue;
        } else if let Some(quote) = marks.quotes.iter().find(|quote| quote.mark == c)
            && !(marks.apart && before.is_alphanumeric())
        {
            string_end(rest, quote)
        } else if marks.escapes && c == '\\' {
            1 + rest.chars().nth(1).map_or(0, char::len_utf8)
        } else {
            c.len_utf8()
        };
        let (taken, after) = rest.split_at_checked(kept).unwrap_or((rest, ""));
        out.push_str(taken);
        before = taken.chars().next_back().unwrap_or(before);
        rest = after;
    }
    out
}

/// Whether the mark after `before` opens a comment: a `#` inside a word does not, nor the `//` of an address.
fn opens_a_comment(before: char, marks: &Marks) -> bool {
    if marks.apart { before.is_whitespace() } else { !(marks.line == "//" && before == ':') }
}

/// Where the block comment `text` starts with ends. One nobody closes is none: `/*` in a regular expression would
/// otherwise take the rest of the file with it.
fn block_end(text: &str, block: &Block) -> Option<usize> {
    let (mut depth, mut at) = (1_usize, text.strip_prefix("/*").map(|_| 2)?);
    while depth > 0 {
        let here = text.get(at..)?;
        let first = here.chars().next()?;
        match here {
            _ if here.starts_with("*/") => (depth, at) = (depth - 1, at + 2),
            _ if block.nests && here.starts_with("/*") => (depth, at) = (depth + 1, at + 2),
            _ => at += first.len_utf8(),
        }
    }
    Some(at)
}

/// Where the string `text` starts with ends, its closing quote counted.
fn string_end(text: &str, quote: &Quote) -> usize {
    let mut chars = text.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        if c == quote.mark {
            return at + c.len_utf8();
        }
        if c == '\n' && !quote.spans {
            return at;
        }
        if c == '\\' && quote.escapes {
            chars.next();
        }
    }
    text.len()
}

#[cfg(test)]
#[path = "scan_text_tests.rs"]
mod tests;
