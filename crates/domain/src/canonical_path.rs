//! A request's path in the one spelling every rule reads (decision 0049): redirects, rewrites, header rules,
//! conditions, middleware, the files of a build and its functions. A visitor may write `/admin` as `/%61dmin`,
//! `//admin`, `/x/../admin` or `/\admin`, and a file, a browser or an app's own URL parser takes each for `/admin`;
//! read as written, one path would meet different rules by its spelling.
//!
//! The spelling is what a browser sends for the path: names split by one slash, `.` and `..` resolved, every ASCII
//! character a browser writes as itself so written, and every other byte as `%` and two upper-case digits. A slash or
//! a backslash inside a name stays encoded, and a `%` that starts no byte is one (`%25`), so reading a canonical path
//! again changes nothing.
//!
//! What a route captures is given back as the visitor wrote it, for `/a%26b` captured into a query is not `/a&b`; and
//! the app is sent the visitor's own path, as Vercel sends it, its steps taken first (`CanonicalPath::stepped`).

use std::ops::Range;

/// The characters that split a path into names: a URL parser reads a backslash as a slash.
const SLASHES: [char; 2] = ['/', '\\'];

#[derive(Debug, Clone, Default)]
pub struct CanonicalPath {
    text: String,
    /// Where the visitor's own spelling differs: the place in `text`, and what the visitor wrote there.
    differs: Vec<(Range<usize>, String)>,
}

/// Two spellings of one path are that path.
impl PartialEq for CanonicalPath {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for CanonicalPath {}

impl CanonicalPath {
    /// `path`, without its query. A path with no slash at its start is one from the root.
    #[must_use]
    pub fn of(path: &str) -> Self {
        let (mut kept, mut rest, mut open) = (Vec::new(), path, false);
        while !rest.is_empty() {
            let after = rest.trim_start_matches(SLASHES);
            let slashes = rest.get(..rest.len() - after.len()).unwrap_or_default();
            let (name, next) = after.split_at(after.find(SLASHES).unwrap_or(after.len()));
            rest = next;
            open = true;
            match steps(name) {
                _ if name.is_empty() => {}
                Some(up) => {
                    if up {
                        kept.pop();
                    }
                }
                None => {
                    kept.push((slashes, name));
                    open = false;
                }
            }
        }
        let mut canonical = Self::default();
        for (slashes, name) in &kept {
            canonical.push("/", if slashes.is_empty() { "/" } else { slashes });
            canonical.push_name(name);
        }
        if open || kept.is_empty() {
            canonical.push("/", "/");
        }
        canonical
    }

    /// `path` with its `.` and `..` resolved and a backslash that splits names written as the slash it is read as, and
    /// otherwise as the visitor wrote it; `None` where it has neither. An app that reads `/admin/../x` as a page under
    /// `/admin` would be sent past the rules in front of `/admin`, which read it as `/x`.
    #[must_use]
    pub fn stepped(path: &str) -> Option<String> {
        let steps = path.contains('\\') || path.split(SLASHES).any(|name| steps(name).is_some());
        steps.then(|| {
            let read = Self::of(path);
            read.as_written(0..read.text.len())
        })
    }

    /// The path, in its one spelling.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Each name of the path decoded, as files are named; `None` where one is not UTF-8, or holds a slash, a backslash
    /// or a NUL, which no name of a file in a build does.
    #[must_use]
    pub fn names(&self) -> Option<Vec<String>> {
        let decoded = |name: &str| {
            let bytes =
                characters(name).flat_map(|(_, one)| escaped(one).map_or(one.bytes().collect(), |b| vec![b]));
            let name = String::from_utf8(bytes.collect()).ok()?;
            (!name.contains(['/', '\\', '\0'])).then_some(name)
        };
        self.text.split('/').filter(|name| !name.is_empty()).map(decoded).collect()
    }

    /// What the visitor wrote for `range` of the path: the path's own text where that cuts through a character the
    /// visitor wrote otherwise.
    #[must_use]
    pub fn as_written(&self, range: Range<usize>) -> String {
        let (mut out, mut at) = (String::new(), range.start);
        let inside = |place: &Range<usize>| range.start <= place.start && place.end <= range.end;
        for (place, written) in self.differs.iter().filter(|(place, _)| inside(place)) {
            out.push_str(self.text.get(at..place.start).unwrap_or_default());
            out.push_str(written);
            at = place.end;
        }
        out.push_str(self.text.get(at..range.end).unwrap_or_default());
        out
    }

    fn push(&mut self, canonical: &str, written: &str) {
        let start = self.text.len();
        self.text.push_str(canonical);
        // Never a backslash as a slash: a browser reads it as one, and other programs do not.
        let written = if canonical == "/" { written.replace('\\', "/") } else { written.to_owned() };
        if written != canonical {
            self.differs.push((start..self.text.len(), written));
        }
    }

    fn push_name(&mut self, name: &str) {
        if name.bytes().all(plain) {
            return self.text.push_str(name);
        }
        for (canonical, written) in characters(name) {
            self.push(&canonical, written);
        }
    }
}

/// Each character of `text` as the canonical path spells it, with what was written for it: one byte where a `%` and
/// two hexadecimal digits stand for it.
fn characters(text: &str) -> impl Iterator<Item = (String, &str)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let encoded = escaped(rest);
        let (written, after) = rest.split_at(if encoded.is_some() { 3 } else { first.len_utf8() });
        rest = after;
        let bytes = encoded.as_ref().map_or(written.as_bytes(), std::slice::from_ref);
        Some((bytes.iter().map(|byte| spelled(*byte)).collect(), written))
    })
}

/// The byte a `%` and two hexadecimal digits at the start of `text` stand for.
fn escaped(text: &str) -> Option<u8> {
    let [b'%', high, low, ..] = *text.as_bytes() else { return None };
    Some(digit(high)? << 4 | digit(low)?)
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok())
}

/// Whether a browser writes `byte` as itself in a name of a path.
fn plain(byte: u8) -> bool {
    byte.is_ascii_graphic() && !b"\"#%/<>?\\`{}".contains(&byte)
}

/// `byte` as the canonical path writes it.
fn spelled(byte: u8) -> String {
    if plain(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }
}

/// Whether `name` is a step rather than a name: `Some(true)` up (`..`), `Some(false)` nowhere (`.`), a dot written
/// either way, as URL parsers read them.
fn steps(name: &str) -> Option<bool> {
    match name.to_ascii_lowercase().replace("%2e", ".").as_str() {
        "." => Some(false),
        ".." => Some(true),
        _ => None,
    }
}

/// `text`, the literal part of a pattern a deploy wrote for paths, as the canonical path spells it.
pub(crate) fn literal(text: &str) -> String {
    characters(text).map(|(spelled, written)| if written == "/" { "/".to_owned() } else { spelled }).collect()
}

/// `src`, a regular expression a deploy wrote for paths, reading the canonical path: a percent-encoded byte in it, and
/// any other character it matches as itself where a path writes that encoded (a space, `é`, `\{`, a `%` that starts no
/// byte), is matched as the canonical path spells it. What a character class (`[...]`) lists is left as it is, and so
/// is a `%` whose digits the expression goes on to match (`%[0-9A-F]{2}`).
pub(crate) fn pattern(src: &str) -> String {
    let (mut out, mut rest, mut class) = (String::with_capacity(src.len()), src.chars(), false);
    loop {
        let byte = escaped(rest.as_str()).filter(|_| !class);
        let Some(first) = rest.next() else { return out };
        // A character after a backslash that stands for itself there, or means something of its own (`\d`).
        let after = if first == '\\' { rest.next() } else { None };
        class = match first {
            '[' => true,
            ']' => false,
            _ => class,
        };
        if let Some(byte) = byte {
            out.push_str(&fancy_regex::escape(&spelled(byte)));
            rest.nth(1);
        } else if !class && spelled_otherwise(after.unwrap_or(first), after.is_some(), rest.as_str()) {
            out.push_str(&format!("(?:{})", literal(&after.unwrap_or(first).to_string())));
        } else {
            out.push(first);
            out.extend(after);
        }
    }
}

/// Whether a regular expression matches `c` as itself, a backslash before it or not, where a path writes it encoded:
/// what comes after it in the expression is `rest`. `<` and `>` are left out, being also part of its syntax.
fn spelled_otherwise(c: char, backslashed: bool, rest: &str) -> bool {
    match c {
        '%' => !digits_may_follow(rest),
        ' ' | '"' | '#' | '`' => true,
        '\\' | '?' | '{' | '}' => backslashed,
        _ => !c.is_ascii(),
    }
}

/// Whether the two digits of a byte may be matched by what comes after its `%` in a regular expression, `rest`: digits,
/// or what can stand for one.
fn digits_may_follow(rest: &str) -> bool {
    let mut rest = rest.chars();
    for _ in 0..2 {
        match rest.next() {
            Some(c) if c.is_ascii_hexdigit() => {}
            Some('[' | '(' | '.') => return true,
            Some('\\') => return rest.next().is_some_and(|c| c.is_ascii_alphanumeric()),
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
#[path = "canonical_path_tests.rs"]
mod tests;
