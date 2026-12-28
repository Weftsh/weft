//! Fenced `sh`/`bash` in `docs/e2e/*.md` that asks `host` must load `tools/e2e/env.sh` first.
//! `host` is defined only there; fences that called it without the load left `$H` empty and the
//! router answered 400 (#1573 review, #1581). `$W` and `r` are the stack's standing vocabulary once
//! env.sh is loaded (`docs/e2e/stack.md`); this gate covers `host` alone, the hole that recurred.

use std::path::Path;

use crate::e2e_fences::{self, FLOWS};
use crate::shell_commands::{self, Command, Opened};

/// A line whose shell comment begins with this skips the load requirement; the rest is the reason.
const ENV_OK: &str = "weft-env:";

const ENV_SH: &str = "tools/e2e/env.sh";

/// Problems in `docs/e2e/*.md` fenced shell: `host` asked before any load of env.sh.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let files = match e2e_fences::flow_files(root) {
        Ok(files) => files,
        Err(error) => return vec![format!("{FLOWS}: cannot read: {error}")],
    };
    let mut problems = Vec::new();
    for path in files {
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let file = rel.display().to_string();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                problems.push(format!("{file}: cannot read: {error}"));
                continue;
            }
        };
        problems.extend(problems_in(&file, &text));
    }
    problems
}

/// Problems for one file's Markdown (used by the gate and unit tests).
pub(crate) fn problems_in(file: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut env_loaded = false;
    for (number, line) in e2e_fences::shell_lines(text) {
        let (code, comment) = e2e_fences::split_comment(line);
        if comment.trim_start().starts_with(ENV_OK) {
            env_loaded = true;
        }
        if let Some(form) = host_before_load(&shell_commands::commands(code), "host …", &mut env_loaded) {
            problems.push(format!(
                "{file}:{number}: `{form}` needs `host` from {ENV_SH}: add `source {ENV_SH}` \
                 at the top of this block (or earlier in this file), or mark the line \
                 `# {ENV_OK} <reason>` when this fence continues another flow's shell"
            ));
        }
    }
    problems
}

/// The form of the first `host` in `commands` that runs before env.sh is loaded, `form` being theirs. `loaded` is
/// what their shell has; a load in a shell inside it stays there.
fn host_before_load(commands: &[Command], form: &'static str, loaded: &mut bool) -> Option<&'static str> {
    let mut first = None;
    for command in commands {
        for block in &command.inside {
            let form = match block.opened {
                Opened::Bracket => "host …",
                Opened::Dollar => "$(host …)",
                Opened::Backtick => "`host …`",
            };
            first = first.or(host_before_load(&block.commands, form, &mut loaded.clone()));
        }
        match command.name() {
            Some("host") if !*loaded => first = first.or(Some(form)),
            Some("source" | ".") if command.argument().is_some_and(|path| path.ends_with(ENV_SH)) => {
                *loaded = true;
            }
            _ => {}
        }
    }
    first
}

#[cfg(test)]
#[path = "e2e_env_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "e2e_env_bash_tests.rs"]
mod bash_tests;
