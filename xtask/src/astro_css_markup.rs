//! Static Astro template inventory: HTML tags, classes and ids present in markup.

use std::collections::BTreeSet;

/// Tags that are valid without appearing in the template (document / universal).
const ALWAYS_TAGS: &[&str] = &["html", "body", "*"];

pub(super) struct Inventory {
    tags: BTreeSet<String>,
    classes: BTreeSet<String>,
    ids: BTreeSet<String>,
}

impl Inventory {
    pub(super) fn from_markup(markup: &str) -> Self {
        let mut tags = BTreeSet::new();
        let mut classes = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let bytes = markup.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes.get(i) == Some(&b'<') {
                i = scan_tag(markup, i, &mut tags, &mut classes, &mut ids);
                continue;
            }
            i += 1;
        }
        for tag in ALWAYS_TAGS {
            tags.insert((*tag).to_owned());
        }
        Self { tags, classes, ids }
    }

    pub(super) fn has(&self, token: &str) -> bool {
        if let Some(name) = token.strip_prefix('.') {
            return self.classes.contains(name);
        }
        if let Some(name) = token.strip_prefix('#') {
            return self.ids.contains(name);
        }
        self.tags.contains(token)
    }
}

/// Frontmatter, `<style>` and `<script>` removed: the static template Astro stamps.
pub(super) fn template_markup(source: &str) -> String {
    let mut rest = source;
    if let Some(body) =
        rest.strip_prefix("---").and_then(|after| after.find("---").map(|end| &after[end + 3..]))
    {
        rest = body;
    }
    let mut out = String::with_capacity(rest.len());
    let mut i = 0;
    while i < rest.len() {
        if let Some(open) = find_open_tag(rest, i, "style") {
            out.push_str(&rest[i..open]);
            i = skip_close_tag(rest, open, "style");
            continue;
        }
        if let Some(open) = find_open_tag(rest, i, "script") {
            out.push_str(&rest[i..open]);
            i = skip_close_tag(rest, open, "script");
            continue;
        }
        out.push_str(&rest[i..]);
        break;
    }
    out
}

pub(super) fn find_open_tag(source: &str, from: usize, name: &str) -> Option<usize> {
    let needle = format!("<{name}");
    let mut search = from;
    while let Some(rel) = source.get(search..)?.find(&needle) {
        let at = search + rel;
        let after = at + needle.len();
        let next = source.as_bytes().get(after).copied().unwrap_or(b'>');
        if next == b'>' || next.is_ascii_whitespace() {
            return Some(at);
        }
        search = after;
    }
    None
}

pub(super) fn skip_close_tag(source: &str, open: usize, name: &str) -> usize {
    let close = format!("</{name}>");
    source.get(open..).and_then(|rest| rest.find(&close)).map_or(source.len(), |n| open + n + close.len())
}

pub(super) fn line_of(text: &str, at: usize) -> usize {
    text.get(..at).map_or(1, |before| before.bytes().filter(|b| *b == b'\n').count() + 1)
}

pub(super) fn ident_at(text: &str, at: usize) -> &str {
    let bytes = text.as_bytes();
    let Some(&first) = bytes.get(at) else {
        return "";
    };
    if !(first.is_ascii_alphabetic() || first == b'_' || first == b'-') {
        return "";
    }
    let mut end = at + 1;
    while let Some(&b) = bytes.get(end) {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            end += 1;
        } else {
            break;
        }
    }
    text.get(at..end).unwrap_or("")
}

fn scan_tag(
    markup: &str,
    at: usize,
    tags: &mut BTreeSet<String>,
    classes: &mut BTreeSet<String>,
    ids: &mut BTreeSet<String>,
) -> usize {
    let bytes = markup.as_bytes();
    if bytes.get(at + 1) == Some(&b'/') || bytes.get(at + 1) == Some(&b'!') {
        return markup.get(at + 1..).and_then(|rest| rest.find('>')).map_or(bytes.len(), |n| at + 1 + n + 1);
    }
    let name = ident_at(markup, at + 1);
    if name.is_empty() {
        return at + 1;
    }
    // Astro / component tags are PascalCase; HTML tags start lowercase.
    if name.starts_with(|c: char| c.is_ascii_lowercase()) {
        tags.insert(name.to_ascii_lowercase());
    }
    let mut i = at + 1 + name.len();
    while i < bytes.len() {
        i = skip_ws(markup, i);
        if i >= bytes.len() {
            break;
        }
        match bytes.get(i).copied() {
            Some(b'>') => return i + 1,
            Some(b'/') if bytes.get(i + 1) == Some(&b'>') => return i + 2,
            _ => {}
        }
        if markup.get(i..).is_some_and(|rest| rest.starts_with("class:list")) {
            let mut after = skip_ws(markup, i + "class:list".len());
            if bytes.get(after) == Some(&b'=') {
                after = skip_ws(markup, after + 1);
                i = collect_attr_values(markup, after, classes);
            } else {
                i = after;
            }
            continue;
        }
        let attr = ident_at(markup, i);
        if attr.is_empty() {
            i += 1;
            continue;
        }
        i += attr.len();
        i = skip_ws(markup, i);
        if bytes.get(i) != Some(&b'=') {
            continue;
        }
        i = skip_ws(markup, i + 1);
        if attr == "class" {
            i = collect_attr_values(markup, i, classes);
        } else if attr == "id" {
            i = collect_attr_values(markup, i, ids);
        } else {
            i = skip_attr_value(markup, i);
        }
    }
    bytes.len()
}

fn collect_attr_values(markup: &str, at: usize, into: &mut BTreeSet<String>) -> usize {
    let bytes = markup.as_bytes();
    if bytes.get(at) == Some(&b'{') {
        let end = skip_matched(markup, at, b'{', b'}');
        extract_string_names(markup.get(at..end).unwrap_or(""), into);
        return end;
    }
    if let Some(q) = bytes.get(at).copied().filter(|b| *b == b'"' || *b == b'\'') {
        let Some(rel) = markup.get(at + 1..).and_then(|rest| rest.find(q as char)) else {
            return bytes.len();
        };
        for name in markup.get(at + 1..at + 1 + rel).unwrap_or("").split_whitespace() {
            if !name.is_empty() {
                into.insert(name.to_owned());
            }
        }
        return at + 1 + rel + 1;
    }
    let name = ident_at(markup, at);
    if !name.is_empty() {
        into.insert(name.to_owned());
    }
    at + name.len()
}

fn extract_string_names(expr: &str, into: &mut BTreeSet<String>) {
    let bytes = expr.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else { break };
        if b == b'"' || b == b'\'' {
            i += 1;
            let start = i;
            while let Some(&c) = bytes.get(i) {
                if c == b {
                    break;
                }
                if c == b'\\' {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            for name in expr.get(start..i).unwrap_or("").split_whitespace() {
                if !name.is_empty() && !name.contains('{') {
                    into.insert(name.to_owned());
                }
            }
            i += 1;
            continue;
        }
        if b == b'`' {
            i += 1;
            let start = i;
            let mut ok = true;
            while let Some(&c) = bytes.get(i) {
                if c == b'`' {
                    break;
                }
                if c == b'$' && bytes.get(i + 1) == Some(&b'{') {
                    ok = false;
                }
                if c == b'\\' {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if ok {
                for name in expr.get(start..i).unwrap_or("").split_whitespace() {
                    if !name.is_empty() {
                        into.insert(name.to_owned());
                    }
                }
            }
            i += 1;
            continue;
        }
        i += 1;
    }
}

fn skip_ws(text: &str, mut i: usize) -> usize {
    let bytes = text.as_bytes();
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

fn skip_attr_value(markup: &str, at: usize) -> usize {
    let bytes = markup.as_bytes();
    if bytes.get(at) == Some(&b'{') {
        return skip_matched(markup, at, b'{', b'}');
    }
    if let Some(q) = bytes.get(at).copied().filter(|b| *b == b'"' || *b == b'\'') {
        return markup
            .get(at + 1..)
            .and_then(|rest| rest.find(q as char))
            .map_or(bytes.len(), |n| at + 1 + n + 1);
    }
    at + ident_at(markup, at).len()
}

pub(super) fn skip_matched(text: &str, at: usize, open: u8, close: u8) -> usize {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&open) {
        return at;
    }
    let mut depth = 0usize;
    let mut i = at;
    while i < bytes.len() {
        match bytes.get(i).copied() {
            Some(b) if b == open => depth += 1,
            Some(b) if b == close => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            Some(quote) if quote == b'"' || quote == b'\'' => {
                i += 1;
                while let Some(&c) = bytes.get(i) {
                    if c == quote {
                        break;
                    }
                    if c == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    text.len()
}
