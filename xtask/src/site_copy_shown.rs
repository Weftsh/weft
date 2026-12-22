//! What a file on weft.sh shows people, apart from the code around it: the text a reader may meet stays where it was,
//! and everything else (code, comments, markup's own style and script) is a space, so each rule over it says the line.

/// The languages the site's words are written in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum In {
    /// A page or component: its frontmatter, its script and its template.
    Astro,
    TypeScript,
    /// The keyless tools' answers, which the tool pages print.
    Rust,
}

impl In {
    pub(super) fn of(file: &str) -> Option<Self> {
        match file.rsplit_once('.')?.1 {
            "astro" => Some(Self::Astro),
            "ts" => Some(Self::TypeScript),
            "rs" => Some(Self::Rust),
            _ => None,
        }
    }
}

/// `source` with all but its words blanked: what strings hold, each between its quotes, and a page's template.
pub(super) fn shown(source: &str, language: In) -> String {
    let chars: Vec<char> = source.chars().collect();
    match language {
        In::Astro => page(source),
        In::TypeScript | In::Rust => strings(&chars, language),
    }
}

/// A page: its frontmatter and scripts read as code, its styles left out, and its template as it is but for comments.
fn page(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    if let Some((front, template)) =
        source.strip_prefix("---").and_then(|after| after.split_at_checked(after.find("\n---")? + 4))
    {
        out.push_str("   ");
        out.push_str(&code(front));
        rest = template;
    }
    let cuts = [("{/*", "*/}"), ("<!--", "-->"), ("<style", "</style>"), ("<script", "</script>")];
    while let Some((at, (open, close))) =
        cuts.iter().filter_map(|cut| Some((rest.find(cut.0)?, *cut))).min_by_key(|(at, _)| *at)
    {
        let (before, from) = rest.split_at(at);
        let end = alone(from).or_else(|| Some(from.find(close)? + close.len())).unwrap_or(from.len());
        let (cut, after) = from.split_at(end);
        out.push_str(before);
        out.push_str(&if open == "<script" { code(cut) } else { blank(cut) });
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Where a tag that closes itself ends, `<script set:html={...} />`: nothing after it is its own.
fn alone(tag: &str) -> Option<usize> {
    let mut depth = 0_usize;
    let mut before = ' ';
    for (at, c) in tag.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '>' if depth == 0 => return (before == '/' && tag.starts_with("<s")).then_some(at + 1),
            _ => {}
        }
        before = c;
    }
    None
}

fn code(source: &str) -> String {
    strings(&source.chars().collect::<Vec<_>>(), In::TypeScript)
}

fn blank(source: &str) -> String {
    source.chars().map(gone).collect()
}

fn gone(c: char) -> char {
    if c == '\n' { '\n' } else { ' ' }
}

/// Reads code a character at a time, keeping what its strings hold.
fn strings(chars: &[char], language: In) -> String {
    let mut out = String::with_capacity(chars.len());
    // How deep in braces each `${` of a template literal was met, to know the `}` that goes back to its text.
    let (mut held, mut depth): (Vec<usize>, usize) = (Vec::new(), 0);
    let mut i = 0;
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let mut keep = |from: usize, to: usize, words: bool| {
        out.extend(chars.iter().take(to).skip(from).map(|c| if words { *c } else { gone(*c) }));
    };
    while i < chars.len() {
        let start = i;
        match (at(i), at(i + 1)) {
            ('/', '/') => {
                i = seek(chars, i, |c, _| c == '\n');
                keep(start, i, false);
            }
            ('/', '*') => {
                i = (seek(chars, i + 2, |c, next| c == '*' && next == '/') + 2).min(chars.len());
                keep(start, i, false);
            }
            // A character of Rust's, quote or not; a lifetime has no quote after it.
            ('\'', _) if language == In::Rust => {
                i += match (at(i + 1), at(i + 2)) {
                    ('\\', _) => 4,
                    (_, '\'') => 3,
                    _ => 1,
                };
                keep(start, i, false);
            }
            ('r', '#') if language == In::Rust && at(i + 2) == '"' => {
                i = (seek(chars, i + 3, |c, next| c == '"' && next == '#') + 2).min(chars.len());
                keep(start, i, true);
            }
            (quote @ ('"' | '\''), _) => {
                i = quoted(chars, i + 1, quote, language);
                keep(start, i, true);
            }
            ('`', _) if language != In::Rust => i = literal(chars, i + 1, &mut held, depth, &mut keep, start),
            ('}', _) if held.last() == Some(&depth) => {
                held.pop();
                i = literal(chars, i + 1, &mut held, depth, &mut keep, start);
            }
            (c, _) => {
                match c {
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                i += 1;
                keep(start, i, false);
            }
        }
    }
    out
}

/// The first place from `i` where `found` holds of a character and the one after it, or the end.
fn seek(chars: &[char], i: usize, found: impl Fn(char, char) -> bool) -> usize {
    let after = |at: usize| chars.get(at + 1).copied().unwrap_or('\0');
    (i..chars.len()).find(|at| chars.get(*at).is_some_and(|c| found(*c, after(*at)))).unwrap_or(chars.len())
}

/// The end of a string whose first quote has been read; one of TypeScript's ends with its line at the latest.
fn quoted(chars: &[char], mut i: usize, quote: char, language: In) -> usize {
    while let Some(c) = chars.get(i) {
        match *c {
            '\\' => i += 1,
            c if c == quote || (c == '\n' && language == In::TypeScript) => return i + 1,
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

/// The text of a template literal, to its end or to the next `${`, which it leaves the caller to read as code.
fn literal(
    chars: &[char],
    mut i: usize,
    held: &mut Vec<usize>,
    depth: usize,
    keep: &mut impl FnMut(usize, usize, bool),
    start: usize,
) -> usize {
    while let Some(c) = chars.get(i) {
        match (*c, chars.get(i + 1)) {
            ('\\', _) => i += 1,
            ('`', _) => {
                keep(start, i + 1, true);
                return i + 1;
            }
            ('$', Some('{')) => {
                held.push(depth);
                keep(start, i, true);
                keep(i, i + 2, false);
                return i + 2;
            }
            _ => {}
        }
        i += 1;
    }
    keep(start, chars.len(), true);
    chars.len()
}
