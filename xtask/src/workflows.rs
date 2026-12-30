//! The workflow lint: pnpm in a GitHub Actions workflow runs from `web/`, whose `package.json` pins pnpm's
//! version and holds the `site` and `dashboard` packages. From the repo's root, corepack takes its own default
//! pnpm, and `pnpm --dir site` looks for `./site`, which is not there: Deploy run 50524990188 failed that way.
//! So every step whose `run:` invokes pnpm sets `working-directory: web` (or a folder under it), or changes
//! into `web/` itself before its first pnpm command. Also holds the CI `rust` job timeout above the gates-step
//! budget so a full-workspace run that finishes every gate cannot still flake-timeout (run 50892613474).
//!
//! Job-level invariants (CI's required `gates` aggregator, npm Trusted Publishing OIDC) live in
//! `workflows_jobs` (decisions 0208 and 0105).

use std::path::Path;

#[cfg(test)]
#[path = "workflows_again_tests.rs"]
mod again_tests;
#[path = "workflows_base.rs"]
mod base;
#[path = "workflows_gh.rs"]
mod gh;
#[path = "workflows_jobs.rs"]
mod jobs;
#[path = "workflows_layout.rs"]
mod layout;
#[cfg(test)]
#[path = "workflows_order_tests.rs"]
mod order_tests;
#[path = "workflows_pip.rs"]
mod pip;
#[path = "workflows_sh.rs"]
mod sh_scripts;
#[path = "workflows_triggers.rs"]
mod triggers;
#[cfg(test)]
#[path = "workflows_walk_tests.rs"]
mod walk_tests;

/// Where the workflows are. Not for a check elsewhere, which asks `holds_steps`.
const DIR: &str = ".github/workflows";
/// Where our own actions are.
const ACTIONS: &str = ".github/actions";

/// Whether `file` holds steps GitHub runs, as a workflow or as an action of ours. Whatever reads such steps asks this: a
/// check that knew the workflows' folder alone let through in an action what it refused in a workflow (#681).
pub(crate) fn holds_steps(file: &str) -> bool {
    let within = |dir: &str| file.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'));
    (within(DIR) || within(ACTIONS)) && (file.ends_with(".yml") || file.ends_with(".yaml"))
}

/// What goes on when GitHub does not answer.
pub(crate) use gh::loses_githubs_answer;
/// What asks GitHub for main's runs and would take a fork's for one.
pub(crate) use jobs::trusts_a_forks_run;
/// What is laid out in another way than the readers here read.
pub(crate) use layout::laid_out_otherwise;
/// What installs into the system's Python.
pub(crate) use pip::installs_into_the_system;

const CI_YML: &str = "ci.yml";

const WHY: &str = "runs pnpm outside web/: set `working-directory: web` on the step (or a folder under web/), or `cd web` before pnpm, so pnpm is the version web/package.json pins and `--dir site`/`--dir dashboard` resolve under web/";

/// Floor for `Plan::EVERYTHING.gate_minutes()` on `ubuntu-latest` (and `WEFT_LINUX_RUNNER`): a ~12-minute
/// full-workspace rust leg must not sit against a 12-minute step cap.
pub(crate) const RUST_STEP_MINUTES_FLOOR: u8 = 18;

/// Minutes the `rust` job must keep beyond the gates-step budget for checkout, toolchain and cache setup/save.
pub(crate) const RUST_JOB_HEADROOM_MINUTES: u8 = 5;

/// What is wrong with the workflows in `DIR`.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let entries = match std::fs::read_dir(root.join(DIR)) {
        Ok(entries) => entries,
        Err(error) => return vec![format!("{DIR} cannot be read: {error}")],
    };
    let mut files = Vec::new();
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.ends_with(".yml") || name.ends_with(".yaml")) {
            continue;
        }
        match std::fs::read_to_string(entry.path()) {
            Ok(text) => files.push((name, text)),
            Err(error) => found.push(format!("{DIR}/{name} cannot be read: {error}")),
        }
    }
    files.sort();
    for (name, text) in &files {
        found.extend(
            problems(text)
                .into_iter()
                .chain(jobs::problems(name, text))
                .chain(sh_scripts::problems(root, text))
                .chain(triggers::problems(text))
                .chain(base::problems(text))
                .map(|(line, problem)| format!("{DIR}/{name}:{line}: {problem}")),
        );
        if name == CI_YML {
            found.extend(rust_timeout_budget(text));
        }
    }
    found.extend(jobs::deploys_what_ci_passes(&files));
    found.extend(jobs::actions_shape(root, &files));
    if files.iter().all(|(name, _)| name != CI_YML) {
        found.push(format!("{DIR}/{CI_YML} is missing: the rust job timeout budget cannot be checked"));
    }
    found
}

/// Whether `ci.yml`'s `rust` job timeout stays above the gates-step budget with setup headroom, and the default
/// step budget itself stays high enough that a ~12-minute full-workspace run cannot flake-timeout.
pub(crate) fn rust_timeout_budget(ci_yml: &str) -> Vec<String> {
    let step = crate::affected::Plan::EVERYTHING.gate_minutes();
    let mut found = Vec::new();
    if step < RUST_STEP_MINUTES_FLOOR {
        found.push(format!(
            "{DIR}/{CI_YML}: Plan::EVERYTHING.gate_minutes() is {step}; need at least {RUST_STEP_MINUTES_FLOOR} so a ~12-minute full-workspace rust leg cannot flake-timeout on ubuntu-latest (run 50892613474)"
        ));
    }
    let Some(job) = rust_job_timeout_minutes(ci_yml) else {
        found.push(format!(
            "{DIR}/{CI_YML}: the rust job has no numeric timeout-minutes; need at least {} (step budget {step} + {RUST_JOB_HEADROOM_MINUTES} for checkout/toolchain/caches)",
            step.saturating_add(RUST_JOB_HEADROOM_MINUTES)
        ));
        return found;
    };
    let need = step.saturating_add(RUST_JOB_HEADROOM_MINUTES);
    if job < need {
        found.push(format!(
            "{DIR}/{CI_YML}: the rust job timeout-minutes is {job}; need at least {need} (gates step {step} + {RUST_JOB_HEADROOM_MINUTES} for checkout/toolchain/caches; run 50892613474)"
        ));
    }
    found
}

/// The `rust` job's own `timeout-minutes` in `ci.yml` (not a step's), when it is a plain number.
pub(crate) fn rust_job_timeout_minutes(text: &str) -> Option<u8> {
    let lines: Vec<&str> = text.lines().collect();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if *line != "  rust:" {
            continue;
        }
        while let Some(next) = lines.get(at) {
            let trimmed = next.trim();
            // A `#` comment (even at column 0) stays inside the job; only a real peer key ends it.
            if ends_yaml_block(next, 2) && *next != "  rust:" {
                break;
            }
            at += 1;
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if indent(next) == 4 && trimmed.starts_with("timeout-minutes:") {
                let value = trimmed.split_once(':')?.1.trim();
                return value.parse().ok();
            }
            if indent(next) == 4 && trimmed == "steps:" {
                break;
            }
        }
        return None;
    }
    None
}

/// A workflow step: the line it starts on, its `working-directory`, and its `run:` script.
#[derive(Debug, Default)]
struct Step {
    line: usize,
    working_directory: Option<String>,
    run: Option<String>,
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Whether `line` ends an indented YAML mapping or sequence under a parent at `parent_indent`.
///
/// Empty lines and `#` comments (at any indent, including column 0) stay inside the block; only a
/// non-empty, non-comment line with `indent(line) <= parent_indent` ends it. Block scalars
/// (`run: |` / `run: >`) are different: a `#` line at that indent ends them per the YAML spec —
/// do not use this helper there.
pub(crate) fn ends_yaml_block(line: &str, parent_indent: usize) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && !trimmed.starts_with('#') && indent(line) <= parent_indent
}

/// A `key: value` line's key and value, with the `- ` of a list item taken off first.
fn key_value(text: &str) -> Option<(&str, &str)> {
    let text = text.strip_prefix("- ").unwrap_or(text);
    let (key, value) = text.split_once(':')?;
    let key = key.trim();
    (!key.is_empty() && (value.is_empty() || value.starts_with(' '))).then(|| (key, value.trim()))
}

fn unquote(value: &str) -> String {
    value.trim_matches(|c| c == '"' || c == '\'').to_owned()
}

/// The steps of a workflow: each list item directly under a job's `steps:`.
fn steps(text: &str) -> Vec<Step> {
    let lines: Vec<&str> = text.lines().collect();
    let mut steps = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if line.trim() != "steps:" {
            continue;
        }
        let steps_indent = indent(line);
        let mut current: Option<Step> = None;
        let mut item_indent = None;
        while let Some(next) = lines.get(at) {
            let trimmed = next.trim();
            if ends_yaml_block(next, steps_indent) {
                break;
            }
            at += 1;
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let is_item =
                trimmed.starts_with("- ") && *item_indent.get_or_insert(indent(next)) == indent(next);
            if is_item {
                steps.extend(current.take());
                current = Some(Step { line: at, ..Step::default() });
            }
            let Some(step) = current.as_mut() else { continue };
            // Inside a `run: |` block, lines are the script, not keys.
            if let Some((key, value)) = key_value(trimmed) {
                match key {
                    "working-directory" => step.working_directory = Some(unquote(value)),
                    "run" => {
                        let block = value.starts_with('|') || value.starts_with('>');
                        let key_indent = if is_item { indent(next) + 2 } else { indent(next) };
                        let one_line = if block { "" } else { jobs::strip_outer_yaml_quotes(value) };
                        let mut script = one_line.to_owned();
                        if block {
                            while let Some(body) = lines.get(at) {
                                if !body.trim().is_empty() && indent(body) <= key_indent {
                                    break;
                                }
                                script.push_str(body.trim());
                                script.push('\n');
                                at += 1;
                            }
                        }
                        step.run = Some(script);
                    }
                    _ => {}
                }
            }
        }
        steps.extend(current.take());
    }
    steps
}

/// Whether a word of a shell command is an invocation of pnpm.
fn is_pnpm(word: &str) -> bool {
    let word = word.trim_start_matches('(');
    word == "pnpm" || word == "corepack pnpm" || word.ends_with("/pnpm")
}

/// The shell commands of a script, split on newlines and on the operators `&&`, `||`, `;` and `|` that are not
/// inside quotes or a `$(...)` substitution, with comments left out. Each command is split into words.
fn commands(script: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for line in script.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let (mut command, mut word, mut quote, mut depth) = (Vec::new(), String::new(), None, 0usize);
        let mut chars = line.chars().peekable();
        let end_word = |word: &mut String, command: &mut Vec<String>| {
            if !word.is_empty() {
                command.push(std::mem::take(word));
            }
        };
        while let Some(c) = chars.next() {
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                } else {
                    word.push(c);
                }
                if c != '$' || q == '\'' {
                    continue;
                }
            }
            match c {
                '\'' | '"' if quote.is_none() => quote = Some(c),
                '$' if chars.peek() == Some(&'(') => {
                    chars.next();
                    depth += 1;
                }
                ')' if depth > 0 => depth -= 1,
                ' ' | '\t' if depth == 0 && quote.is_none() => end_word(&mut word, &mut command),
                '&' | '|' | ';' if depth == 0 && quote.is_none() => {
                    if chars.peek() == Some(&c) {
                        chars.next();
                    }
                    end_word(&mut word, &mut command);
                    if !command.is_empty() {
                        out.push(std::mem::take(&mut command));
                    }
                }
                _ => word.push(c),
            }
        }
        end_word(&mut word, &mut command);
        if !command.is_empty() {
            out.push(command);
        }
    }
    out
}

fn in_web(dir: &str) -> bool {
    let dir = dir.trim_start_matches('(').trim_start_matches("./").trim_end_matches('/');
    if dir.split('/').any(|part| part == "..") {
        return false;
    }
    dir == "web" || dir.starts_with("web/")
}

/// Whether a step runs pnpm from outside `web/`.
fn outside_web(step: &Step) -> bool {
    let Some(script) = &step.run else { return false };
    let mut here_is_web = step.working_directory.as_deref().is_some_and(in_web);
    let mut outer: Option<bool> = None;
    for words in commands(script) {
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let opened = words.first().copied().unwrap_or_default().starts_with('(');
        let mut words = words;
        if let Some(first) = words.first_mut() {
            *first = first.trim_start_matches('(');
        }
        // A subshell, `(cd web && pnpm ...)`, runs in its own directory: afterwards the step is back where it was.
        if opened {
            outer = Some(outer.unwrap_or(here_is_web));
        }
        match words.as_slice() {
            ["cd", dir, ..] => here_is_web = in_web(dir),
            ["cd"] => here_is_web = false,
            _ => {
                // `pnpm`, or `corepack pnpm`, as the command word (after `VAR=value` prefixes).
                let mut rest = words.iter().skip_while(|word| word.contains('=') && !word.starts_with('-'));
                let first = rest.next().copied().unwrap_or_default();
                let invokes =
                    is_pnpm(first) || (first == "corepack" && rest.next().is_some_and(|word| is_pnpm(word)));
                if invokes && !here_is_web {
                    return true;
                }
            }
        }
        if words.last().is_some_and(|word| word.ends_with(')'))
            && let Some(before) = outer.take()
        {
            here_is_web = before;
        }
    }
    false
}

/// The problems in one workflow's text, each with the line of the step it is in.
pub(crate) fn problems(text: &str) -> Vec<(usize, String)> {
    steps(text)
        .into_iter()
        .filter(outside_web)
        .map(|step| {
            let first = step
                .run
                .as_deref()
                .map(commands)
                .unwrap_or_default()
                .into_iter()
                .map(|words| words.join(" "))
                .find(|command| command.contains("pnpm"))
                .unwrap_or_default();
            (step.line, format!("the step `{first}` {WHY}"))
        })
        .collect()
}

#[cfg(test)]
#[path = "workflows_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "workflows_gates_tests.rs"]
mod gates_tests;

#[cfg(test)]
#[path = "workflows_actions_tests.rs"]
mod actions_tests;
