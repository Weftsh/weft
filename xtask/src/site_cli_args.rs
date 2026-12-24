//! Parse top-level `weft` subcommand names from `bins/cli/src/args.rs` `enum Command`.

use std::collections::BTreeSet;

use crate::scan::strip_comments_preserving_newlines;

pub(crate) const ARGS_RS: &str = "bins/cli/src/args.rs";

/// Top-level `weft` subcommands declared in `bins/cli/src/args.rs` `enum Command`.
pub(crate) fn commands_from_args(source: &str) -> Result<BTreeSet<String>, String> {
    let source = strip_comments_preserving_newlines(source);
    let body = enum_body(&source, "Command").ok_or_else(|| {
        format!("{ARGS_RS}: no `enum Command` (or its body) for the weft CLI subcommand gate")
    })?;
    let mut names = BTreeSet::new();
    let mut pending_names: Vec<String> = Vec::new();
    let mut pending_aliases: Vec<String> = Vec::new();
    let mut depth = 0usize;
    for raw in body.lines() {
        let line = raw.trim();
        if !line.is_empty() && depth == 0 {
            if let Some(attrs) = line.strip_prefix("#[") {
                // Only `#[command(...)]` on the variant itself — never `#[arg(...)]` on fields.
                if attrs.starts_with("command(") {
                    collect_command_attrs(attrs, &mut pending_names, &mut pending_aliases);
                }
            } else if !line.starts_with("///")
                && let Some(variant) = variant_name(line)
            {
                if let Some(explicit) = pending_names.first() {
                    names.insert(explicit.clone());
                } else {
                    names.insert(to_kebab(&variant));
                }
                names.extend(pending_aliases.drain(..));
                pending_names.clear();
            }
        }
        depth = brace_depth_after(line, depth);
    }
    if names.is_empty() {
        return Err(format!("{ARGS_RS}: `enum Command` declares no variants"));
    }
    Ok(names)
}

fn enum_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let marker = format!("enum {name}");
    let start = source.find(&marker)?;
    let after = source.get(start + marker.len()..)?;
    let open = after.find('{')?;
    let body_start = start + marker.len() + open + 1;
    let body = source.get(body_start..)?;
    let mut depth = 1usize;
    for (i, c) in body.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return body.get(..i);
                }
            }
            _ => {}
        }
    }
    None
}

fn brace_depth_after(line: &str, mut depth: usize) -> usize {
    for c in line.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth
}

fn variant_name(line: &str) -> Option<String> {
    let ident: String = line.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if ident.is_empty() || !ident.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    let rest = line.get(ident.len()..)?.trim_start();
    if rest.starts_with('{') || rest.starts_with('(') || rest.starts_with(',') || rest.is_empty() {
        return Some(ident);
    }
    None
}

fn collect_command_attrs(attrs: &str, names: &mut Vec<String>, aliases: &mut Vec<String>) {
    for (key, value) in attr_string_values(attrs) {
        match key.as_str() {
            "name" => names.push(value),
            "alias" => aliases.push(value),
            _ => {}
        }
    }
    for value in attr_string_list_values(attrs, "aliases") {
        aliases.push(value);
    }
}

fn attr_string_values(attrs: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && !byte_at(bytes, i).is_ascii_alphabetic() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && (byte_at(bytes, i).is_ascii_alphanumeric() || byte_at(bytes, i) == b'_') {
            i += 1;
        }
        if key_start == i {
            break;
        }
        let Some(key) = attrs.get(key_start..i).map(str::to_owned) else {
            break;
        };
        while i < bytes.len() && byte_at(bytes, i).is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || byte_at(bytes, i) != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && byte_at(bytes, i).is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || byte_at(bytes, i) != b'"' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && byte_at(bytes, i) != b'"' {
            i += 1;
        }
        if i < bytes.len() {
            if let Some(value) = attrs.get(val_start..i).map(str::to_owned) {
                out.push((key, value));
            }
            i += 1;
        }
    }
    out
}

fn attr_string_list_values(attrs: &str, key: &str) -> Vec<String> {
    let Some(at) = attrs.find(key) else {
        return Vec::new();
    };
    let Some(after) = attrs.get(at + key.len()..) else {
        return Vec::new();
    };
    let Some(eq) = after.find('=') else {
        return Vec::new();
    };
    let Some(after_eq) = after.get(eq + 1..).map(str::trim_start) else {
        return Vec::new();
    };
    let Some(rest) = after_eq.strip_prefix('[') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut depth = 1usize;
    let mut i = 0usize;
    let bytes = rest.as_bytes();
    while i < bytes.len() {
        match byte_at(bytes, i) {
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            b'"' => {
                i += 1;
                let start = i;
                while i < bytes.len() && byte_at(bytes, i) != b'"' {
                    i += 1;
                }
                if i < bytes.len()
                    && let Some(value) = rest.get(start..i).map(str::to_owned)
                {
                    out.push(value);
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn byte_at(bytes: &[u8], i: usize) -> u8 {
    bytes.get(i).copied().unwrap_or(0)
}

/// Clap's default `RenameRule::KebabCase` for subcommand enum variants.
pub(crate) fn to_kebab(pascal: &str) -> String {
    let chars: Vec<char> = pascal.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().copied().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                let prev = chars.get(i - 1).copied().unwrap_or('A');
                let next_lower = chars.get(i + 1).copied().is_some_and(char::is_lowercase);
                if prev.is_lowercase() || (prev.is_uppercase() && next_lower) {
                    out.push('-');
                }
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::commands_from_args;
    use crate::scan::{Strings, at_the_edges};

    #[test]
    fn is_asked_the_hard_cases() {
        let strings = Strings::Read("a command's own name and its aliases are in them");
        let commands = "pub enum Command {\n    #[command(name = \"who-am-i\")]\n    Whoami,\n}";
        at_the_edges(commands, strings, |text| {
            commands_from_args(text).is_ok_and(|names| names.contains("who-am-i"))
        });
    }
}
