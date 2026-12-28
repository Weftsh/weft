//! What the static gates read of TypeScript, SQL, TOML, YAML and shell once their comments are gone, as `scan_rust.rs`
//! is for Rust. One reader a language: a gate that cut a line at the first `//` itself took the rest of
//! `"https://weft.sh"` for a comment, and passed whatever stood after it on that line.
//!
//! Each keeps every newline, so a line keeps its number, and every string as it was written. Where a file is not
//! clear, text is kept rather than dropped: a gate then says too much, which somebody sees, never too little.

/// How a language writes its comments and its strings.
struct Marks {
    line: &'static str,
    blocks: Blocks,
    /// Each character that opens and closes a string, and what may stand in one.
    quotes: &'static [Quote],
    /// Whether a comment starts only after a space or at the start of a line, as YAML's `#` does.
    apart: bool,
    /// Whether a backslash takes the next character with it outside strings, as in a regular expression.
    escapes: bool,
}

/// What a reader makes of `/* … */`.
enum Blocks {
    /// It is text like any other.
    Stay,
    /// It is a comment, and one may stand in another.
    Nest,
    /// It is a comment where nothing else can be meant (`clear_block_end`), and else stays.
    WhereClear,
}

struct Quote {
    mark: char,
    escapes: bool,
    /// Whether it may run over the end of a line. One that may not ends there, so an apostrophe in prose costs a line.
    spans: bool,
}

/// Its block comments stay in. `/*` also stands in a page's own text (`api/*`) and in regular expressions (`/[/*]/`),
/// which only a parser tells from a comment, and one taken for a comment hides every line up to the next `*/`.
const TYPESCRIPT: Marks = Marks {
    line: "//",
    blocks: Blocks::Stay,
    quotes: &[
        Quote { mark: '"', escapes: true, spans: false },
        Quote { mark: '\'', escapes: true, spans: false },
        Quote { mark: '`', escapes: true, spans: true },
    ],
    apart: false,
    escapes: true,
};

/// For a check that refuses what it cannot read, and so may not read a comment as code.
const TYPESCRIPT_CODE: Marks = Marks { blocks: Blocks::WhereClear, ..TYPESCRIPT };

/// Postgres's: block comments nest, and a doubled quote closes a string and opens the next, which comes to the same.
const SQL: Marks = Marks {
    line: "--",
    blocks: Blocks::Nest,
    quotes: &[
        Quote { mark: '\'', escapes: false, spans: true },
        Quote { mark: '"', escapes: false, spans: true },
    ],
    apart: false,
    escapes: false,
};

/// YAML's and a shell's: a `#` inside a word (`a#b`) is part of it.
const HASH: Marks =
    Marks { line: "#", blocks: Blocks::Stay, quotes: HASH_QUOTES, apart: true, escapes: false };

/// A `#` outside a string is always a comment, with a space before it (`[dependencies] # a`) or none.
const TOML: Marks = Marks { apart: false, ..HASH };

const HASH_QUOTES: &[Quote] =
    &[Quote { mark: '"', escapes: true, spans: false }, Quote { mark: '\'', escapes: false, spans: false }];

/// TypeScript, TSX or JavaScript without its `//` comments; its `/* … */` ones stay. The `//` of an address in a page's
/// own text (`https://`) is none.
pub(crate) fn strip_ts_comments(text: &str) -> String {
    strip(text, &TYPESCRIPT)
}

/// The same without its `/* … */` comments too, but for a comment of either kind that may be none: that stays, and nothing
/// after it is hidden.
pub(crate) fn strip_all_ts_comments(text: &str) -> String {
    strip(text, &TYPESCRIPT_CODE)
}

/// SQL without its `--` and nested `/* … */` comments.
pub(crate) fn strip_sql_comments(text: &str) -> String {
    strip(text, &SQL)
}

/// YAML or shell without its `#` comments. TOML has its own reader.
pub(crate) fn strip_hash_comments(text: &str) -> String {
    strip(text, &HASH)
}

/// TOML without its `#` comments.
pub(crate) fn strip_toml_comments(text: &str) -> String {
    strip(text, &TOML)
}

fn strip(text: &str, marks: &Marks) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = '\n';
    while let Some(c) = rest.chars().next() {
        let kept = if rest.starts_with(marks.line) && opens_a_comment(&out, rest, marks) {
            rest = rest.find('\n').and_then(|end| rest.get(end..)).unwrap_or_default();
            continue;
        } else if let Some(end) = match marks.blocks {
            Blocks::Stay => None,
            Blocks::Nest => block_end(rest),
            Blocks::WhereClear => clear_block_end(before, rest),
        } {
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

/// Whether the mark `text` starts with, after the code `kept` so far, opens a comment: a `#` inside a word does not, nor
/// the `//` of an address, nor for a check that may hide no code one in the text of a page. A `//` that starts its line
/// always does.
fn opens_a_comment(kept: &str, text: &str, marks: &Marks) -> bool {
    if marks.apart {
        return kept.chars().next_back().is_none_or(char::is_whitespace);
    }
    let starts_its_line = || kept.rsplit('\n').next().is_none_or(|line| line.trim().is_empty());
    let of_a_page =
        || matches!(marks.blocks, Blocks::WhereClear) && !starts_its_line() && closes_a_tag_before_it(text);
    !(marks.line == "//" && (kept.ends_with(':') || of_a_page()))
}

/// Whether the first line of `text` closes a tag that it did not open, as `// b</p>` in `<p>a // b</p>` does. What stands
/// behind that tag is not asked: the `<Gone>` of `call<Gone>()` there would pass for one that opens.
fn closes_a_tag_before_it(text: &str) -> bool {
    let (mut rest, mut open) = (text.lines().next().unwrap_or_default(), 0_usize);
    while let Some(at) = rest.find(['<', '/']) {
        let here = rest.get(at..).unwrap_or_default();
        let behind = here.get(1..).unwrap_or_default();
        let closes = here.starts_with("</") || here.starts_with("/>");
        if closes && open == 0 {
            return true;
        } else if closes {
            open -= 1;
        } else if here.starts_with('<') && behind.starts_with(|c: char| c.is_ascii_alphabetic() || c == '>') {
            open += 1;
        }
        // A `</>` holds both marks and closes one.
        rest = here.strip_prefix("</").unwrap_or(behind);
    }
    false
}

/// Where the block comment `text` starts with ends, those inside it counted. One nobody closes is none, so it takes
/// nothing with it.
fn block_end(text: &str) -> Option<usize> {
    let (mut depth, mut at) = (1_usize, text.strip_prefix("/*").map(|_| 2)?);
    while depth > 0 {
        let here = text.get(at..)?;
        let first = here.chars().next()?;
        match here {
            _ if here.starts_with("*/") => (depth, at) = (depth - 1, at + 2),
            _ if here.starts_with("/*") => (depth, at) = (depth + 1, at + 2),
            _ => at += first.len_utf8(),
        }
    }
    Some(at)
}

/// Where the block comment `text` starts with ends, when it is surely one. A `/*` inside a word or a class (`api/*`,
/// `/[/*]/`) is none, and one with another `/*` before the next `*/` may be a page's own text (`Disallow: /*`), as may
/// one whose `*/` stands before a word (`*/5 * * * *`).
fn clear_block_end(before: char, text: &str) -> Option<usize> {
    let (inside, after) = text.strip_prefix("/*")?.split_once("*/")?;
    let opens = before.is_whitespace() || "({,;".contains(before);
    let closes = after.chars().next().is_none_or(|c| c.is_whitespace() || ")}],;".contains(c));
    let clear = opens && closes && !inside.contains("/*");
    clear.then_some("/*".len() + inside.len() + "*/".len())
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
