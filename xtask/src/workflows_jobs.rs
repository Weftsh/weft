//! Job-level workflow invariants held beside the pnpm lint: CI's required `gates` aggregator must
//! watch every parallel leg (decision 0208), and any job that publishes with npm Trusted Publishing
//! (OIDC) must not set the footguns that break it (decision 0105; see `workflows_npm`).

use super::{ends_yaml_block, indent, key_value, unquote};

#[path = "workflows_npm.rs"]
mod npm;
#[path = "workflows_steps.rs"]
mod steps;
#[path = "workflows_supply.rs"]
mod supply;

/// What two workflows say that must agree.
pub(super) use steps::deploys_what_ci_passes;

/// Problems in one workflow file beyond the pnpm-outside-web rule.
pub(crate) fn problems(name: &str, text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    if name == "ci.yml" || name == "ci.yaml" {
        found.extend(ci_gates_problems(text));
    }
    found.extend(npm::npm_oidc_problems(text));
    found.extend(supply::problems(name, text));
    found
}

/// Re-export for fixture tests beside this module.
#[cfg(test)]
pub(super) use npm::npm_oidc_problems;

/// A workflow job: name, condition, needs, whether it asks for OIDC (`id-token: write`), and steps.
#[derive(Debug, Default)]
pub(super) struct Job {
    pub(super) name: String,
    pub(super) line: usize,
    if_condition: Option<String>,
    needs: Vec<String>,
    pub(super) id_token_write: bool,
    pub(super) env: Vec<(String, String)>,
    /// The whole job body (for `needs.<job>.result` searches).
    body: String,
    pub(super) steps: Vec<JobStep>,
}

#[derive(Debug, Default)]
pub(super) struct JobStep {
    pub(super) line: usize,
    pub(super) uses: Option<String>,
    pub(super) run: Option<String>,
    pub(super) continue_on_error: bool,
    pub(super) with: Vec<(String, String)>,
    pub(super) env: Vec<(String, String)>,
}

/// Top-level jobs under `jobs:`.
pub(super) fn jobs(text: &str) -> Vec<Job> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if line.trim() != "jobs:" || indent(line) != 0 {
            continue;
        }
        let jobs_indent = indent(line);
        let job_indent = jobs_indent + 2;
        while let Some(next) = lines.get(at) {
            let trimmed = next.trim();
            // A column-0 `#` comment inside `jobs:` is still in the block (valid YAML).
            if ends_yaml_block(next, jobs_indent) {
                break;
            }
            if trimmed.is_empty() || trimmed.starts_with('#') {
                at += 1;
                continue;
            }
            if indent(next) != job_indent || !trimmed.ends_with(':') || trimmed.starts_with('-') {
                at += 1;
                continue;
            }
            let name = trimmed.trim_end_matches(':').to_owned();
            let line_no = at + 1;
            at += 1;
            let start = at;
            while let Some(body_line) = lines.get(at) {
                if ends_yaml_block(body_line, job_indent) {
                    break;
                }
                at += 1;
            }
            let Some(body_lines) = lines.get(start..at) else { continue };
            let mut job = parse_job_body(name, line_no, body_lines);
            job.body = body_lines.join("\n");
            out.push(job);
        }
    }
    out
}

struct Body<'a> {
    lines: &'a [&'a str],
    at: usize,
    job_line: usize,
    in_steps: bool,
    steps_indent: usize,
    item_indent: Option<usize>,
    in_with: bool,
    in_step_env: bool,
    in_job_env: bool,
    job_env_indent: usize,
}

fn parse_job_body(name: String, line: usize, body_lines: &[&str]) -> Job {
    let mut job = Job { name, line, ..Job::default() };
    let mut body = Body {
        lines: body_lines,
        at: 0,
        job_line: line,
        in_steps: false,
        steps_indent: 0,
        item_indent: None,
        in_with: false,
        in_step_env: false,
        in_job_env: false,
        job_env_indent: 0,
    };
    let mut current_step: Option<JobStep> = None;
    while let Some(raw) = body.lines.get(body.at) {
        let t = raw.trim();
        let i = indent(raw);
        body.at += 1;
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if body.in_steps && i > body.steps_indent {
            take_step_line(&mut job, &mut current_step, raw, t, i, &mut body);
            continue;
        }
        if body.in_steps {
            body.in_steps = false;
            job.steps.extend(current_step.take());
            body.in_with = false;
            body.in_step_env = false;
        }
        if body.in_job_env && i > body.job_env_indent {
            if let Some((key, value)) = key_value(t) {
                job.env.push((key.to_owned(), unquote(value)));
            }
            continue;
        }
        body.in_job_env = false;
        apply_job_key(&mut job, t, i, &mut body);
    }
    job.steps.extend(current_step.take());
    job
}

fn take_step_line(
    job: &mut Job,
    current: &mut Option<JobStep>,
    raw: &str,
    trimmed: &str,
    indent_cols: usize,
    body: &mut Body<'_>,
) {
    let is_item = trimmed.starts_with("- ") && *body.item_indent.get_or_insert(indent_cols) == indent_cols;
    if is_item {
        job.steps.extend(current.take());
        *current = Some(JobStep { line: body.job_line + body.at, ..JobStep::default() });
        body.in_with = false;
        body.in_step_env = false;
    }
    if let Some(step) = current.as_mut() {
        fill_step(step, raw, trimmed, is_item, body);
    }
}

fn apply_job_key(job: &mut Job, trimmed: &str, indent_cols: usize, body: &mut Body<'_>) {
    let Some((key, value)) = key_value(trimmed) else { return };
    match key {
        "if" => job.if_condition = Some(unquote(value)),
        "needs" => job.needs = parse_needs(value, &mut body.at, body.lines, indent_cols),
        "steps" => {
            body.in_steps = true;
            body.steps_indent = indent_cols;
            body.item_indent = None;
        }
        "env" => {
            body.in_job_env = true;
            body.job_env_indent = indent_cols;
        }
        "id-token" if unquote(value) == "write" => job.id_token_write = true,
        "permissions" => read_id_token_write(job, indent_cols, body),
        _ => {}
    }
}

fn read_id_token_write(job: &mut Job, block_indent: usize, body: &mut Body<'_>) {
    while let Some(perm) = body.lines.get(body.at) {
        let pt = perm.trim();
        if ends_yaml_block(perm, block_indent) {
            break;
        }
        body.at += 1;
        if pt.is_empty() || pt.starts_with('#') {
            continue;
        }
        if let Some(("id-token", v)) = key_value(pt)
            && unquote(v) == "write"
        {
            job.id_token_write = true;
        }
    }
}

fn fill_step(step: &mut JobStep, raw: &str, trimmed: &str, is_item: bool, body: &mut Body<'_>) {
    let i = indent(raw);
    let Some((key, value)) = key_value(trimmed) else { return };
    match key {
        "uses" => {
            body.in_with = false;
            body.in_step_env = false;
            step.uses = Some(unquote(value));
        }
        "continue-on-error" => {
            body.in_with = false;
            body.in_step_env = false;
            step.continue_on_error = matches!(unquote(value).as_str(), "true");
        }
        "with" => {
            body.in_with = true;
            body.in_step_env = false;
        }
        "env" => {
            body.in_step_env = true;
            body.in_with = false;
        }
        "run" => {
            body.in_with = false;
            body.in_step_env = false;
            step.run = Some(read_run_script(value, is_item, i, body));
        }
        other if body.in_with => step.with.push((other.to_owned(), unquote(value))),
        other if body.in_step_env => step.env.push((other.to_owned(), unquote(value))),
        _ => {
            body.in_with = false;
            body.in_step_env = false;
        }
    }
}

fn read_run_script(value: &str, is_item: bool, key_line_indent: usize, body: &mut Body<'_>) -> String {
    let block = value.starts_with('|') || value.starts_with('>');
    if !block {
        // Keep a matching outer YAML quote pair off so `commands` sees `npm publish …`, not one
        // quoted word. Unlike `unquote` (trim_matches), leave `echo "hi"` alone.
        return strip_outer_yaml_quotes(value).to_owned();
    }
    let key_indent = if is_item { key_line_indent + 2 } else { key_line_indent };
    let mut script = String::new();
    while let Some(line) = body.lines.get(body.at) {
        if !line.trim().is_empty() && indent(line) <= key_indent {
            break;
        }
        script.push_str(line.trim());
        script.push('\n');
        body.at += 1;
    }
    script
}

/// Drop one matching outer `"` or `'` pair. Does not unescape YAML (`\"`, `''`); the rest of this
/// parser treats values the same way.
fn strip_outer_yaml_quotes(value: &str) -> &str {
    let value = value.trim();
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return value;
    };
    if first != '"' && first != '\'' {
        return value;
    }
    let Some(last) = chars.next_back() else {
        return value;
    };
    if last == first { chars.as_str() } else { value }
}

fn parse_needs(value: &str, at: &mut usize, lines: &[&str], key_indent: usize) -> Vec<String> {
    let value = value.trim();
    if value.is_empty() {
        let mut names = Vec::new();
        while let Some(line) = lines.get(*at) {
            let t = line.trim();
            if ends_yaml_block(line, key_indent) {
                break;
            }
            *at += 1;
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some(name) = t.strip_prefix("- ") {
                names.push(unquote(name.trim()));
            }
        }
        return names;
    }
    if let Some(inner) = value.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return inner.split(',').map(|s| unquote(s.trim())).filter(|s| !s.is_empty()).collect();
    }
    vec![unquote(value)]
}

/// CI's required `gates` job must watch every other job (decision 0208).
pub(super) fn ci_gates_problems(text: &str) -> Vec<(usize, String)> {
    let jobs = jobs(text);
    let Some(gates) = jobs.iter().find(|j| j.name == "gates") else {
        return vec![(
            1,
            "ci.yml has no `gates` job: the required aggregator is missing (decision 0208)".into(),
        )];
    };
    let mut found = Vec::new();
    let if_ok =
        gates.if_condition.as_deref().is_some_and(|c| c.contains("always()") && c.contains("!cancelled()"));
    if !if_ok {
        found.push((
            gates.line,
            "gates must set `if: always() && !cancelled()` so a skipped optional leg never skips the \
             required aggregator (decision 0208)"
                .into(),
        ));
    }
    for job in jobs.iter().filter(|j| j.name != "gates") {
        if !gates.needs.iter().any(|n| n == &job.name) {
            found.push((
                gates.line,
                format!(
                    "gates.needs is missing `{}`: every CI job must appear there so a new parallel leg \
                     cannot bypass the required check (decision 0208)",
                    job.name
                ),
            ));
        }
        let needle = format!("needs.{}.result", job.name);
        if !gates.body.contains(&needle) {
            found.push((
                gates.line,
                format!(
                    "gates does not check `needs.{}.result`: every CI job's result must be judged so a \
                     red parallel leg cannot stay green (decision 0208)",
                    job.name
                ),
            ));
        }
    }
    found
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn parse_needs_inline_list() {
        let lines: &[&str] = &[];
        let mut at = 0;
        assert_eq!(parse_needs("[plan, rust, site]", &mut at, lines, 4), vec!["plan", "rust", "site"]);
    }

    #[test]
    fn jobs_reads_gates_and_oidc() {
        let text = r#"
jobs:
  plan:
    runs-on: ubuntu-latest
    steps:
      - run: true
  gates:
    if: always() && !cancelled()
    needs: [plan]
    steps:
      - env:
          PLAN: ${{ needs.plan.result }}
        run: "[ \"$PLAN\" = success ]"
  npm:
    permissions:
      id-token: write
    steps:
      - uses: actions/setup-node@v4
        with:
          node-version: "20"
      - run: npm publish --access public
"#;
        let parsed = jobs(text);
        assert_eq!(parsed.iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["plan", "gates", "npm"]);
        let gates = parsed.iter().find(|j| j.name == "gates").unwrap();
        assert_eq!(gates.needs, ["plan"]);
        assert!(gates.if_condition.as_deref().unwrap().contains("always()"));
        assert!(gates.body.contains("needs.plan.result"));
        let npm = parsed.iter().find(|j| j.name == "npm").unwrap();
        assert!(npm.id_token_write);
        assert!(npm.steps.iter().any(|s| s.run.as_deref().is_some_and(|r| r.contains("npm publish"))));
    }
}
