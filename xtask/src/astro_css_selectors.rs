//! Selector tokens from scoped CSS that Astro would stamp with `data-astro-cid-*`.

use super::astro_css_markup::{ident_at, skip_matched};

pub(super) struct Hit {
    pub(super) at: usize,
    pub(super) token: String,
}

/// Element, class and id tokens outside `:global(...)`, comments, keyframes and at-rule headers.
pub(super) fn dead_in_css(css: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut i = 0;
    let bytes = css.as_bytes();
    while i < bytes.len() {
        i = skip_ws_comments(css, i);
        if i >= bytes.len() {
            break;
        }
        if bytes.get(i) == Some(&b'@') {
            i = skip_at_rule(css, i, &mut hits);
            continue;
        }
        let sel_start = i;
        while i < bytes.len() && bytes.get(i) != Some(&b'{') {
            if bytes.get(i) == Some(&b'/') && bytes.get(i + 1) == Some(&b'*') {
                i = skip_comment(css, i);
                continue;
            }
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        check_selector_list(css.get(sel_start..i).unwrap_or(""), sel_start, &mut hits);
        i = skip_block(css, i);
    }
    hits
}

fn skip_at_rule(css: &str, at: usize, hits: &mut Vec<Hit>) -> usize {
    let rest = css.get(at..).unwrap_or("");
    let name_end = rest
        .get(1..)
        .and_then(|r| r.find(|c: char| !c.is_ascii_alphanumeric() && c != '-'))
        .map_or(rest.len(), |n| n + 1);
    let name = rest.get(1..name_end).unwrap_or("").to_ascii_lowercase();
    let after_name = at + name_end;
    if matches!(name.as_str(), "keyframes" | "font-face" | "property" | "font-feature-values") {
        let mut i = skip_ws_comments(css, after_name);
        if name == "keyframes" {
            i += ident_at(css, i).len();
            i = skip_ws_comments(css, i);
        }
        return skip_block(css, i);
    }
    let mut i = after_name;
    let bytes = css.as_bytes();
    while i < bytes.len() && bytes.get(i) != Some(&b'{') {
        if bytes.get(i) == Some(&b'/') && bytes.get(i + 1) == Some(&b'*') {
            i = skip_comment(css, i);
            continue;
        }
        i += 1;
    }
    if i >= bytes.len() {
        return i;
    }
    let body_start = i + 1;
    let body_end = skip_block(css, i) - 1;
    for hit in dead_in_css(css.get(body_start..body_end).unwrap_or("")) {
        hits.push(Hit { at: body_start + hit.at, token: hit.token });
    }
    body_end + 1
}

fn check_selector_list(list: &str, base: usize, hits: &mut Vec<Hit>) {
    let mut part_start = 0;
    let mut depth = 0usize;
    let bytes = list.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                check_one_selector(list.get(part_start..i).unwrap_or(""), base + part_start, hits);
                part_start = i + 1;
            }
            _ => {}
        }
    }
    check_one_selector(list.get(part_start..).unwrap_or(""), base + part_start, hits);
}

fn check_one_selector(sel: &str, base: usize, hits: &mut Vec<Hit>) {
    let bytes = sel.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else { break };
        if b.is_ascii_whitespace() || matches!(b, b'+' | b'>' | b'~' | b',' | b'|' | b']') {
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = skip_comment(sel, i);
            continue;
        }
        if b == b':' {
            let name_start = if bytes.get(i + 1) == Some(&b':') { i + 2 } else { i + 1 };
            let name = ident_at(sel, name_start);
            let after = name_start + name.len();
            if name.eq_ignore_ascii_case("global") && sel.as_bytes().get(after) == Some(&b'(') {
                i = skip_matched(sel, after, b'(', b')');
                continue;
            }
            i = if sel.as_bytes().get(after) == Some(&b'(') {
                skip_matched(sel, after, b'(', b')')
            } else {
                after
            };
            continue;
        }
        if b == b'[' {
            i = skip_matched(sel, i, b'[', b']');
            continue;
        }
        if b == b'.' {
            let name = ident_at(sel, i + 1);
            if !name.is_empty() {
                hits.push(Hit { at: base + i, token: format!(".{name}") });
            }
            i = i + 1 + name.len();
            continue;
        }
        if b == b'#' {
            let name = ident_at(sel, i + 1);
            if !name.is_empty() {
                hits.push(Hit { at: base + i, token: format!("#{name}") });
            }
            i = i + 1 + name.len();
            continue;
        }
        if b == b'*' {
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || b == b'-' {
            let name = ident_at(sel, i);
            if !name.is_empty()
                && !name.eq_ignore_ascii_case("from")
                && !name.eq_ignore_ascii_case("to")
                && !name.chars().all(|c| c.is_ascii_digit() || c == '%')
            {
                hits.push(Hit { at: base + i, token: name.to_ascii_lowercase() });
            }
            i += name.len();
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

fn skip_ws_comments(text: &str, mut i: usize) -> usize {
    loop {
        i = skip_ws(text, i);
        if text.as_bytes().get(i) == Some(&b'/') && text.as_bytes().get(i + 1) == Some(&b'*') {
            i = skip_comment(text, i);
            continue;
        }
        return i;
    }
}

fn skip_comment(text: &str, at: usize) -> usize {
    text.get(at + 2..).and_then(|rest| rest.find("*/")).map_or(text.len(), |n| at + 2 + n + 2)
}

fn skip_block(text: &str, at: usize) -> usize {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b'{') {
        return at;
    }
    let mut depth = 0usize;
    let mut i = at;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'/') && bytes.get(i + 1) == Some(&b'*') {
            i = skip_comment(text, i);
            continue;
        }
        match bytes.get(i).copied() {
            Some(b'{') => depth += 1,
            Some(b'}') => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    text.len()
}
