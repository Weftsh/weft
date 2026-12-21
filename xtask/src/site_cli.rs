//! `weft <subcommand>` named in `web/site/src/**` must be a real top-level CLI command from
//! `bins/cli/src/args.rs` (`enum Command`, including `#[command(name = …)]` / `alias`). Stops copy-paste
//! Quick starts like `weft up` (PR #88) reaching weft.sh when clap has no such subcommand.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const ARGS_RS: &str = "bins/cli/src/args.rs";
const SITE_SRC: &str = "web/site/src";

/// Placeholder tokens authors use in docs instead of a real subcommand.
const PLACEHOLDERS: &[&str] = &["subcommand", "command", "cmd", "args", "options", "usage"];

/// Top-level `weft` subcommands declared in `bins/cli/src/args.rs` `enum Command`.
pub(crate) fn commands_from_args(source: &str) -> Result<BTreeSet<String>, String> {
    let body = enum_body(source, "Command").ok_or_else(|| {
        format!("{ARGS_RS}: no `enum Command` (or its body) for the weft CLI subcommand gate")
    })?;
    let mut names = BTreeSet::new();
    let mut pending_names: Vec<String> = Vec::new();
    let mut pending_aliases: Vec<String> = Vec::new();
    for raw in body.lines() {
        let line = strip_line_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#[") {
            collect_command_attrs(attrs, &mut pending_names, &mut pending_aliases);
            continue;
        }
        if line.starts_with("///") || line.starts_with("#[doc") {
            continue;
        }
        let Some(variant) = variant_name(line) else {
            continue;
        };
        if let Some(explicit) = pending_names.first() {
            names.insert(explicit.clone());
        } else {
            names.insert(to_kebab(&variant));
        }
        names.extend(pending_aliases.drain(..));
        pending_names.clear();
    }
    if names.is_empty() {
        return Err(format!("{ARGS_RS}: `enum Command` declares no variants"));
    }
    Ok(names)
}

/// Problems for one file's text against `commands` (used by the gate and unit tests).
pub(crate) fn problems_in(path: &str, text: &str, commands: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        for sub in invocations_on(line) {
            if sub.starts_with('-') {
                continue; // `weft --help` / `weft --version`
            }
            if PLACEHOLDERS.contains(&sub.as_str()) {
                continue;
            }
            // Clear prose is ignored by only matching command-like contexts (backticks / `$ weft`).
            if commands.contains(&sub) {
                continue;
            }
            out.push(format!(
                "{path}:{}: `weft {sub}` is not a top-level CLI subcommand in {ARGS_RS} \
                 (enum Command / #[command(name|alias)]); use a real command such as `weft deploy`",
                line_no + 1
            ));
        }
    }
    out
}

/// Every `web/site/src/**` mention of `weft <subcommand>` must exist in `bins/cli/src/args.rs`.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let args = match std::fs::read_to_string(root.join(ARGS_RS)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{ARGS_RS}: {error}")],
    };
    let commands = match commands_from_args(&args) {
        Ok(commands) => commands,
        Err(error) => return vec![error],
    };
    let files = match site_files(root) {
        Ok(files) => files,
        Err(error) => return vec![format!("{SITE_SRC}: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("{}: {error}", rel.display()));
                continue;
            }
        };
        problems.extend(problems_in(&rel.display().to_string(), &text, &commands));
    }
    problems
}

fn site_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let dir = root.join(SITE_SRC);
    let mut out = Vec::new();
    let mut stack = vec![dir];
    while let Some(here) = stack.pop() {
        for entry in std::fs::read_dir(&here)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.') {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if matches!(ext, "astro" | "ts" | "tsx" | "js" | "mjs" | "css" | "md" | "json" | "txt" | "svg") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// `weft <token>` only in command-like contexts: `` `weft …` ``, `` \`weft …\` ``, or `$ weft` / `> weft`.
/// Bare product prose ("weft does", "weft hosted") is ignored (PR #88).
fn invocations_on(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    found.extend(backtick_invocations(line));
    found.extend(prompt_invocations(line));
    found.sort();
    found.dedup();
    found
}

fn backtick_invocations(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    // Markdown / Astro: `weft deploy …`  and TS template escapes: \`weft mcp\`
    for (open, close) in [("`", "`"), ("\\`", "\\`")] {
        let mut from = 0;
        while let Some(at) = line[from..].find(open) {
            let start = from + at + open.len();
            let Some(end_rel) = line[start..].find(close) else {
                break;
            };
            let inner = &line[start..start + end_rel];
            from = start + end_rel + close.len();
            if let Some(sub) = first_weft_subcommand(inner) {
                found.push(sub);
            }
        }
    }
    found
}

fn prompt_invocations(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    for prompt in ["$ weft ", "> weft "] {
        let mut from = 0;
        while let Some(at) = line[from..].find(prompt) {
            let start = from + at + prompt.len();
            from = start;
            let rest = &line[start..];
            let token: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .map(|c| c.to_ascii_lowercase())
                .collect();
            if !token.is_empty() {
                found.push(token);
            }
        }
    }
    found
}

fn first_weft_subcommand(inner: &str) -> Option<String> {
    let trimmed = inner.trim();
    // CLI invocations are the lowercase binary (`weft deploy`); product copy uses `Weft …`.
    let rest = trimmed.strip_prefix("weft")?;
    if !rest.starts_with(|c: char| c.is_ascii_whitespace()) {
        return None; // `weft.sh` / `weftEvents`, not a CLI invocation
    }
    let rest = rest.trim_start();
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if token.is_empty() { None } else { Some(token) }
}

fn enum_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let marker = format!("enum {name}");
    let start = source.find(&marker)?;
    let after = &source[start + marker.len()..];
    let open = after.find('{')?;
    let body_start = start + marker.len() + open + 1;
    let mut depth = 1usize;
    for (i, c) in source[body_start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&source[body_start..body_start + i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn variant_name(line: &str) -> Option<String> {
    let ident: String = line.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if ident.is_empty() || !ident.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    let rest = line[ident.len()..].trim_start();
    if rest.starts_with('{') || rest.starts_with('(') || rest.starts_with(',') || rest.is_empty() {
        return Some(ident);
    }
    None
}

fn collect_command_attrs(attrs: &str, names: &mut Vec<String>, aliases: &mut Vec<String>) {
    // #[command(name = "copy-from", alias = "cf")] or aliases = ["a", "b"]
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
        while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        if key_start == i {
            break;
        }
        let key = attrs[key_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'"' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != b'"' {
            i += 1;
        }
        if i < bytes.len() {
            out.push((key, attrs[val_start..i].to_string()));
            i += 1;
        }
    }
    out
}

fn attr_string_list_values(attrs: &str, key: &str) -> Vec<String> {
    let needle = format!("{key}");
    let Some(at) = attrs.find(&needle) else {
        return Vec::new();
    };
    let after = &attrs[at + needle.len()..];
    let Some(eq) = after.find('=') else {
        return Vec::new();
    };
    let after_eq = after[eq + 1..].trim_start();
    let Some(rest) = after_eq.strip_prefix('[') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut depth = 1usize;
    let mut i = 0usize;
    let bytes = rest.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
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
                while i < bytes.len() && bytes[i] != b'"' {
                    i += 1;
                }
                if i < bytes.len() {
                    out.push(rest[start..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn strip_line_comment(line: &str) -> &str {
    match line.find("//") {
        Some(at) if !line[..at].contains('"') => &line[..at],
        _ => line,
    }
}

/// Clap's default `RenameRule::KebabCase` for subcommand enum variants.
fn to_kebab(pascal: &str) -> String {
    let chars: Vec<char> = pascal.chars().collect();
    let mut out = String::new();
    for (i, c) in chars.iter().copied().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                let prev = chars[i - 1];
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
#[path = "site_cli_tests.rs"]
mod tests;
