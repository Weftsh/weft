//! Workflows must not invoke a bash script with `sh` / `/bin/sh`: on Ubuntu runners `/bin/sh` is
//! dash, which ignores the shebang and crashes on bashisms (`<<<`, `printf '\xNN'`). Caught in
//! review on PR #121 for `tools/release/extend-sums.sh`; this gate holds every workflow.

use std::path::{Path, PathBuf};

const WHY: &str = "on Ubuntu `/bin/sh` is dash, which ignores the shebang and breaks on bashisms: use `bash` instead (PR #121)";

/// Problems in one workflow: each `sh` / `/bin/sh` invocation of a repo script whose shebang is bash.
pub(crate) fn problems(root: &Path, text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for step in super::steps(text) {
        let Some(script) = step.run.as_deref() else {
            continue;
        };
        for words in super::commands(script) {
            let Some(invoked) = sh_invoked_script(&words) else {
                continue;
            };
            let invoked = strip_dot_slash(invoked);
            if !repo_relative(invoked) {
                continue;
            }
            let Some(rel) = under_working_directory(step.working_directory.as_deref(), invoked) else {
                continue;
            };
            let path = root.join(&rel);
            if !path.is_file() || !bash_shebang(&path) {
                continue;
            }
            let line = line_of(text, invoked, step.line).unwrap_or(step.line);
            found.push((line, format!("`sh {rel}` runs a bash script under dash ({WHY})")));
        }
    }
    found
}

/// Resolve `script` under a step's `working-directory` when that directory is repo-relative.
fn under_working_directory(working_directory: Option<&str>, script: &str) -> Option<String> {
    let Some(dir) = working_directory.map(strip_dot_slash).filter(|d| !d.is_empty()) else {
        return Some(script.to_owned());
    };
    if !repo_relative(dir) {
        return None;
    }
    let joined = PathBuf::from(dir).join(script);
    let rel = joined.to_string_lossy().replace('\\', "/");
    repo_relative(&rel).then_some(rel)
}

/// The script path a command passes to `sh` / `/bin/sh`, if any (`sh -e ./tools/x.sh` → `./tools/x.sh`).
fn sh_invoked_script(words: &[String]) -> Option<&str> {
    let mut words =
        words.iter().map(String::as_str).skip_while(|word| word.contains('=') && !word.starts_with('-'));
    let cmd = words.next()?;
    if !is_sh(cmd) {
        return None;
    }
    let mut skip_next = false;
    for arg in words {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "-" {
            return Some(arg);
        }
        if is_sh_flag(arg) {
            // `sh -c '…'` runs a command string; the path is not fed to dash as a script file.
            if flag_requests_command_string(arg) {
                return None;
            }
            // `-o` / `+o` take the next word as the option name (`sh -o errexit tools/x.sh`).
            if flag_takes_option_name(arg) {
                skip_next = true;
            }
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

/// A short `sh` option (`-e`, `+e`, `-eu`) — not `--long` and not a lone `-` / `+`.
fn is_sh_flag(arg: &str) -> bool {
    let bytes = arg.as_bytes();
    matches!(bytes, [b'-' | b'+', second, ..] if *second != b'-')
}

fn flag_requests_command_string(arg: &str) -> bool {
    arg == "-c" || arg == "+c" || (is_sh_flag(arg) && arg.contains('c'))
}

fn flag_takes_option_name(arg: &str) -> bool {
    arg == "-o" || arg == "+o"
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

/// The 1-based line at or after `from_line` that names `rel`; `None` if only the step is known.
fn line_of(text: &str, rel: &str, from_line: usize) -> Option<usize> {
    (1..)
        .zip(text.lines())
        .skip(from_line.saturating_sub(1))
        .find(|(_, line)| {
            let t = line.trim();
            !t.is_empty() && !t.starts_with('#') && t.contains(rel)
        })
        .map(|(at, _)| at)
}

#[cfg(test)]
#[path = "workflows_sh_tests.rs"]
mod tests;
