//! A release that a workflow downloads from another project comes from a cache first. GitHub refused one such download
//! (403) for as long as the action tried, and that alone stopped a deploy (#628, run 51467335623). So a step that
//! downloads one comes right after the `actions/cache` step that keeps what it brings, and runs only when that cache
//! had nothing; a tool names its version, and the cache is named by it, so that a new version is never the old one. A job
//! that may save no cache only restores one, which another job of its workflow then has to keep.

use super::supply::SHIPS;
use super::{Job, JobStep, indent, key_value};
use crate::scan::strip_hash_comments;

/// The action that installs a tool from its project's release.
const INSTALLS: &str = "taiki-e/install-action@";
/// The action that brings a cache, and keeps what the job then put there when there was none.
const KEEPS: &str = "actions/cache@";
/// How a script asks GitHub for the files of a release.
const FETCHES: &str = "gh release download";
/// The ways a workflow names its own repository, whose releases are Weft's.
const OURS: [&str; 4] =
    ["Weftsh/weft", "$GITHUB_REPOSITORY", "${GITHUB_REPOSITORY}", "${{ github.repository }}"];

/// The problems in the workflow `name`. What is shipped is built from no cache at all (decision 0215).
pub(super) fn problems(name: &str, text: &str, jobs: &[Job]) -> Vec<(usize, String)> {
    if SHIPS.contains(&name) {
        return Vec::new();
    }
    let all: Vec<&JobStep> = jobs.iter().flat_map(|job| &job.steps).collect();
    jobs.iter().flat_map(|job| uncached(text, &job.steps, &all)).collect()
}

/// The same for the steps of one job, or of an action, in `text`, where `kept` are the steps that may keep a cache for them.
pub(super) fn uncached(text: &str, steps: &[JobStep], kept: &[&JobStep]) -> Vec<(usize, String)> {
    let text = strip_hash_comments(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    let mut before: Option<&JobStep> = None;
    for step in steps {
        if downloads_a_release(step)
            && let Some(problem) = not_cached(step, before.filter(|cache| keeps(cache, kept, &lines)), &lines)
        {
            found.push((step.line, format!("{problem} (docs/working/gates.md, \"CI budget\")")));
        }
        before = Some(step);
    }
    found
}

/// Whether `step` keeps what it brings, or brings what one of `kept` keeps: of the same name and the same paths, without
/// which GitHub finds nothing.
fn keeps(step: &JobStep, kept: &[&JobStep], lines: &[&str]) -> bool {
    let is = |step: &JobStep, action| step.uses.as_deref().is_some_and(|uses| uses.starts_with(action));
    let given = |step: &JobStep| -> Vec<String> {
        let given = body(step, lines).iter().map(|line| line.trim().to_owned());
        given.skip_while(|line| line != "with:").filter(|line| !line.is_empty()).collect()
    };
    is(step, KEEPS)
        || is(step, "actions/cache/restore@")
            && kept.iter().any(|kept| is(kept, KEEPS) && given(kept) == given(step))
}

fn installs(step: &JobStep) -> bool {
    step.uses.as_deref().is_some_and(|uses| uses.starts_with(INSTALLS))
}

fn downloads_a_release(step: &JobStep) -> bool {
    installs(step)
        || step.run.as_deref().is_some_and(|run| {
            (run.contains("curl ") && run.contains("/releases/")) || fetches_anothers_release(run)
        })
}

/// Whether `gh release download` in `run` names a repository that is not this one.
fn fetches_anothers_release(run: &str) -> bool {
    let run = run.replace("\\\n", " ");
    run.lines().flat_map(|line| line.split(FETCHES).skip(1)).any(|asked| {
        let named = ["--repo", "-R"].iter().find_map(|flag| asked.split_once(&format!(" {flag}")));
        named.is_some_and(|(_, repo)| {
            let repo = repo.trim_start_matches([' ', '=', '"', '\'']);
            !OURS.iter().filter_map(|ours| repo.strip_prefix(ours)).any(|rest| {
                !rest.starts_with(|next: char| next.is_ascii_alphanumeric() || "-_.".contains(next))
            })
        })
    })
}

/// `before` is the step right before it that has a cache. Why a refusal of the download in `step` would fail the run, or a cache would answer with something else.
fn not_cached(step: &JobStep, before: Option<&JobStep>, lines: &[&str]) -> Option<String> {
    let Some(cache) = before else {
        return Some(
            "downloads a release with no cached copy to fall back on, so one refusal by its host fails the run: put an \
             `actions/cache` step that keeps it right before"
                .to_owned(),
        );
    };
    let id = own_key(cache, lines, "id").unwrap_or_default();
    let missed = format!("steps.{id}.outputs.cache-hit != 'true'");
    if id.is_empty() || !own_key(step, lines, "if").is_some_and(|when| when.contains(&missed)) {
        return Some(format!(
            "downloads a release also when the cache before it has it: give that step an `id`, and this one \
             `if: {missed}`"
        ));
    }
    if !installs(step) {
        return None;
    }
    let tools = with(step, "tool")?;
    if let Some(tool) = tools.split(',').find(|tool| !tool.contains('@')) {
        return Some(format!(
            "installs `{tool}` at whatever version is newest, which a cache cannot name: say `{tool}@<version>`"
        ));
    }
    let key = format!("tools-{}", tools.replace(',', "-"));
    if with(cache, "key") != Some(key.as_str()) {
        return Some(format!("installs `{tools}` from a cache of another name: its key is `{key}`"));
    }
    let kept: Vec<&str> = body(cache, lines).iter().flat_map(|line| line.split_whitespace()).collect();
    tools.split(',').filter_map(|tool| tool.split('@').next()).find_map(|tool| {
        let program = format!("~/.cargo/bin/{tool}");
        (!kept.contains(&program.as_str())).then(|| {
            format!("installs `{tool}`, which the cache before it does not keep: add `{program}` to its path")
        })
    })
}

fn with<'a>(step: &'a JobStep, name: &str) -> Option<&'a str> {
    step.with.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

/// The lines of a step, from its `- ` to the next thing no deeper than it.
pub(super) fn body<'a>(step: &JobStep, lines: &'a [&'a str]) -> &'a [&'a str] {
    let rest = lines.get(step.line.saturating_sub(1)..).unwrap_or_default();
    let depth = rest.first().map_or(0, |line| indent(line));
    let more = rest.iter().skip(1).take_while(|line| line.trim().is_empty() || indent(line) > depth).count();
    rest.get(..=more).unwrap_or(rest)
}

/// A key of the step itself (`id`, `if`), not one under its `with:` or `env:`.
pub(super) fn own_key<'a>(step: &JobStep, lines: &'a [&'a str], name: &str) -> Option<&'a str> {
    let lines = body(step, lines);
    let depth = lines.first().map_or(0, |line| indent(line)) + 2;
    lines.iter().enumerate().find_map(|(at, line)| {
        let own = if at == 0 { line.trim().strip_prefix("- ")? } else { line.trim() };
        let (key, value) = key_value(own).filter(|_| at == 0 || indent(line) == depth)?;
        (key == name).then_some(value)
    })
}

#[cfg(test)]
#[path = "workflows_downloads_tests.rs"]
mod tests;
