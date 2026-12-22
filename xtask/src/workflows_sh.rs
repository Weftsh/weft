//! Workflows must not invoke a bash script with `sh` / `/bin/sh`: on Ubuntu runners `/bin/sh` is
//! dash, which ignores the shebang and crashes on bashisms (`<<<`, `printf '\xNN'`). Caught in
//! review on PR #121 for `tools/release/extend-sums.sh`; this gate holds every workflow.

use std::path::Path;

const WHY: &str = "on Ubuntu `/bin/sh` is dash, which ignores the shebang and breaks on bashisms: use `bash` instead (PR #121)";

/// Problems in one workflow: each `sh` / `/bin/sh` invocation of a repo script whose shebang is bash.
pub(crate) fn problems(root: &Path, text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for step in super::steps(text) {
        let Some(script) = step.run.as_deref() else {
            continue;
        };
        for words in super::commands(script) {
            let Some(rel) = sh_invoked_script(&words) else {
                continue;
            };
            let rel = strip_dot_slash(rel);
            if !repo_relative(rel) {
                continue;
            }
            let path = root.join(rel);
            if !path.is_file() || !bash_shebang(&path) {
                continue;
            }
            let line = line_of(text, rel).unwrap_or(step.line);
            found.push((line, format!("`sh {rel}` runs a bash script under dash ({WHY})")));
        }
    }
    found
}

/// The script path a command passes to `sh` / `/bin/sh`, if any (`sh -e ./tools/x.sh` → `./tools/x.sh`).
fn sh_invoked_script(words: &[String]) -> Option<&str> {
    let mut words =
        words.iter().map(String::as_str).skip_while(|word| word.contains('=') && !word.starts_with('-'));
    let cmd = words.next()?;
    if !is_sh(cmd) {
        return None;
    }
    for arg in words {
        if arg.starts_with('-') && arg != "-" {
            continue;
        }
        return Some(arg);
    }
    None
}

fn is_sh(cmd: &str) -> bool {
    // `bash` / `/bin/bash` must not match: they end in `bash`, not `/sh`.
    cmd == "sh" || cmd.ends_with("/sh")
}

fn strip_dot_slash(path: &str) -> &str {
    path.strip_prefix("./").unwrap_or(path)
}

fn repo_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.starts_with('$')
        && !path.contains("..")
        && !path.contains("${")
}

/// Whether the file's first line names bash as the interpreter.
fn bash_shebang(path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Some(first) = text.lines().next() else {
        return false;
    };
    shebang_is_bash(first)
}

fn shebang_is_bash(line: &str) -> bool {
    let line = line.trim();
    let Some(rest) = line.strip_prefix("#!") else {
        return false;
    };
    let parts: Vec<&str> = rest.split_whitespace().collect();
    match parts.as_slice() {
        ["bash", ..] => true,
        [interp, ..] if interp.ends_with("/bash") => true,
        [env, args @ ..] if *env == "env" || env.ends_with("/env") => {
            args.iter().find(|a| !a.starts_with('-')).is_some_and(|a| *a == "bash" || a.ends_with("/bash"))
        }
        _ => false,
    }
}

/// The 1-based line that names `rel` (for a clear message); `None` if only the step is known.
fn line_of(text: &str, rel: &str) -> Option<usize> {
    (1..)
        .zip(text.lines())
        .find(|(_, line)| {
            let t = line.trim();
            !t.is_empty() && !t.starts_with('#') && t.contains(rel)
        })
        .map(|(at, _)| at)
}

#[cfg(test)]
#[path = "workflows_sh_tests.rs"]
mod tests;
