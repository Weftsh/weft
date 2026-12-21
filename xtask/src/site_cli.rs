//! `weft <subcommand>` named in `web/site/src/**` must be a real top-level CLI command from
//! `bins/cli/src/args.rs` (`enum Command`, including `#[command(name = …)]` / `alias`). Stops copy-paste
//! Quick starts like `weft up` (PR #88) reaching weft.sh when clap has no such subcommand.

#[path = "site_cli_args.rs"]
mod site_cli_args;

use site_cli_args::ARGS_RS;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const SITE_SRC: &str = "web/site/src";

/// Placeholder tokens authors use in docs instead of a real subcommand.
const PLACEHOLDERS: &[&str] = &["subcommand", "command", "cmd", "args", "options", "usage"];

pub(crate) use site_cli_args::commands_from_args;
#[cfg(test)]
pub(crate) use site_cli_args::to_kebab;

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

/// Command-like contexts: backticks, `$ weft` / `> weft`, and `"weft …"` / `'weft …'` string literals
/// (PR #88 `commands: ["weft up", …]`). Bare product prose is ignored.
fn invocations_on(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    found.extend(backtick_invocations(line));
    found.extend(prompt_invocations(line));
    found.extend(quoted_invocations(line));
    found.sort();
    found.dedup();
    found
}

fn backtick_invocations(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    // Markdown / Astro: `weft deploy …`  and TS template escapes: \`weft mcp\`
    for (open, close) in [("`", "`"), ("\\`", "\\`")] {
        let mut from = 0;
        while let Some(at) = line.get(from..).and_then(|rest| rest.find(open)) {
            let start = from + at + open.len();
            let Some(end_rel) = line.get(start..).and_then(|rest| rest.find(close)) else {
                break;
            };
            let Some(inner) = line.get(start..start + end_rel) else {
                break;
            };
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
        while let Some(at) = line.get(from..).and_then(|rest| rest.find(prompt)) {
            let start = from + at + prompt.len();
            from = start;
            let Some(rest) = line.get(start..) else {
                break;
            };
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

/// Double- and single-quoted string literals whose whole contents are a `weft …` invocation.
fn quoted_invocations(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    for quote in ['"', '\''] {
        let mut from = 0;
        while let Some(at) = line.get(from..).and_then(|rest| rest.find(quote)) {
            let start = from + at + 1;
            let Some(end_rel) = unescaped_quote_end(line.get(start..).unwrap_or(""), quote) else {
                break;
            };
            let Some(inner) = line.get(start..start + end_rel) else {
                break;
            };
            from = start + end_rel + 1;
            if let Some(sub) = first_weft_subcommand(inner) {
                found.push(sub);
            }
        }
    }
    found
}

fn unescaped_quote_end(rest: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if c == quote {
            return Some(i);
        }
    }
    None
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

#[cfg(test)]
#[path = "site_cli_tests.rs"]
mod tests;
