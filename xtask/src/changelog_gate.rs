//! What a change says in the changelog's place (decision 0110): a note in a message of one of its own commits, when it
//! changes what users are promised; beside a note, what tries it (`changelog_walk.rs`); and nothing in `CHANGELOG.md`
//! itself, which a release alone writes.
//!
//! Every change adding its line in one place there cost 19 merges settled by hand in the day to 23 December 2026, and
//! put lines under a release that did not have them (#362). The way before this one holds until a release's section
//! names a pull request, which the first one written from the notes does.

use std::path::Path;
use std::process::Command;

use super::push::Refused;
use super::{FILE, is_release, promised, walk};
use crate::Result;
use crate::affected;

/// The script that reads the notes, for this gate and for the release.
const SCRIPT: &str = "tools/lib/changelog.sh";

/// Whose commits are asked.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Change<'a> {
    /// GitHub's checkout of a pull request: its first parent is the newest `main`, its second the pull request.
    Merged,
    /// A branch as it stands here, since it last met this commit.
    Since(&'a str),
    /// What a push brings: the branch at `sha`, since it left `base`.
    Pushed { base: &'a str, sha: &'a str },
}

impl<'a> Change<'a> {
    /// What a workflow GitHub started with `event` is asked about. A push to `main` is asked nothing: its notes are in
    /// the pull requests it merged, each of which was asked.
    pub(crate) fn of_event(event: Option<&str>) -> Option<Self> {
        (event == Some("pull_request")).then_some(Self::Merged)
    }
}

/// Refuses `change` when it needs a note and has none, or writes in the changelog as only a release does. When git
/// cannot say, that is an error too.
pub(crate) fn hold(root: &Path, change: Change<'_>) -> Result {
    let (before, own) = match change {
        Change::Merged => (commit(root, "HEAD^1")?, commit(root, "HEAD^2")?),
        Change::Since(base) => (met(root, base, "HEAD")?, "HEAD".to_owned()),
        Change::Pushed { base, sha } => (left(root, base, sha)?, sha.to_owned()),
    };
    // What is pushed need not be what is checked out: all that is said of it is read from its commit.
    let (at, changed) = if let Change::Pushed { sha, .. } = change {
        (sha, Some(committed(root, &before, sha)?))
    } else {
        ("HEAD", affected::changed_files(root, &before)?)
    };
    let changed =
        changed.ok_or_else(|| format!("git has no commit {before}, which this change is compared with"))?;
    let writes = match change {
        _ if !changed.iter().any(|path| path == FILE) => None,
        Change::Pushed { .. } => Some(git(root, &["show", &format!("{at}:{FILE}")])?),
        _ => Some(std::fs::read_to_string(root.join(FILE))?),
    };
    let notes = notes(root, &before, &own, None)?;
    if writes.is_some() || promised(&changed).is_some() {
        says_it(root, &before, &changed, writes.as_deref(), &notes)?;
    }
    if notes.is_empty() { Ok(()) } else { walk::hold(root, (&before, &own), at, &notes) }
}

/// Refuses a change that needs a note and has none in `notes`, or that makes the changelog `writes` and not as only a
/// release does.
fn says_it(root: &Path, before: &str, changed: &[String], writes: Option<&str>, notes: &str) -> Result {
    let was = git(root, &["show", &format!("{before}:{FILE}")])?;
    let by_release = written_by_release(&was);
    if let (true, Some(is)) = (by_release, writes) {
        // Trimmed as `git` trims what it answers.
        if let Some(why) = not_a_releases(&was, is.trim_end()) {
            return Err(Refused(format!(
                "{why}. Only a release writes {FILE} (decision 0110): take it back with `git checkout {before} -- \
                 {FILE}`, and say what this change gives a user in a commit message, on one line:\n  {ONE_MORE}"
            ))
            .into());
        }
    }
    let Some(what) = promised(changed) else { return Ok(()) };
    if (writes.is_some() && !by_release) || !notes.is_empty() {
        return Ok(());
    }
    Err(Refused(format!(
        "{what}, and none of this change's own commits says what it gives them. Say it in the message of one, on one \
         line that starts with `Changelog:` (decision 0110); one more commit is enough:\n  {ONE_MORE}"
    ))
    .into())
}

/// The commit that adds a note.
const ONE_MORE: &str =
    "git commit --allow-empty -m 'Changelog: <what a user can now do, or what no longer goes wrong>'";

/// Whether releases write the changelog `text` from the notes: one of their sections names a pull request, as `(#350)`.
fn written_by_release(text: &str) -> bool {
    released(text).iter().any(|(_, body)| {
        body.split("(#").skip(1).any(|rest| {
            let end = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            end.len() < rest.len() && end.starts_with([')', ','])
        })
    })
}

/// Why the changelog `is` is not `was` with a release's section added, or `None`. What still stood under
/// `## Unreleased` may go, into that section.
fn not_a_releases(was: &str, is: &str) -> Option<String> {
    let (before, after) = (released(was), released(is));
    let kept: Vec<_> =
        after.iter().filter(|(name, _)| before.iter().any(|(known, _)| known == name)).collect();
    if let Some((name, _)) = before.iter().find(|section| !kept.contains(section)) {
        return Some(format!("{FILE}: the section `{name}` is not as its release has it"));
    }
    if kept.len() == after.len() {
        return Some(format!("{FILE} changed, and no release's section is new in it"));
    }
    let waiting: Vec<&str> = unreleased(was).collect();
    unreleased(is)
        .find(|line| !waiting.contains(line))
        .map(|line| format!("{FILE}: \"{line}\" is new under `## Unreleased`"))
}

/// Each release's heading in `text`, with what stands under it.
fn released(text: &str) -> Vec<(&str, String)> {
    let mut sections: Vec<(&str, String)> = Vec::new();
    for line in text.lines().skip_while(|line| !is_release(line)) {
        match sections.last_mut() {
            Some((_, body)) if !line.starts_with("## ") => {
                body.push_str(line);
                body.push('\n');
            }
            _ => sections.push((line, String::new())),
        }
    }
    for (_, body) in &mut sections {
        body.truncate(body.trim_end().len());
    }
    sections
}

/// The lines under `## Unreleased` in `text` that say something.
fn unreleased(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .skip_while(|line| *line != "## Unreleased")
        .skip(1)
        .take_while(|line| !line.starts_with("## "))
        .filter(|line| !line.trim().is_empty())
}

/// The notes of the commits `own` has and `before` does not, nor `released`.
pub(super) fn notes(root: &Path, before: &str, own: &str, released: Option<&str>) -> Result<String> {
    let mut script = Command::new("sh");
    script.arg(root.join(SCRIPT)).args(["own", before, own]).args(released);
    said(script.current_dir(root))
}

fn commit(root: &Path, name: &str) -> Result<String> {
    git(root, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")]).map_err(|_| {
        format!("git has no {name} here: the changelog's gate reads a pull request merged into main, with its history")
            .into()
    })
}

/// The files that differ between two commits. A moved one is named at both places, and `-z` quotes no name.
fn committed(root: &Path, from: &str, to: &str) -> Result<Vec<String>> {
    let names = git(root, &["diff", "--name-only", "--no-renames", "-z", from, to, "--"])?;
    Ok(names.split('\0').filter(|name| !name.is_empty()).map(str::to_owned).collect())
}

/// Where the branch at `sha` left `main`. `base` can be older than the `main` the branch was joined with: the merger
/// fetches that by its commit (`tools/factory/merge.py`). What GitHub merged into `main` since is not the branch's.
fn left(root: &Path, base: &str, sha: &str) -> Result<String> {
    let met = met(root, base, sha)?;
    let range = format!("{met}..{sha}");
    let line = git(root, &["log", "--first-parent", "--reverse", "--format=%H %s", &range, "--"])?;
    let merged = |entry: &str| {
        let (id, subject) = entry.split_once(' ')?;
        subject.starts_with("Merge pull request #").then(|| id.to_owned())
    };
    Ok(line.lines().map_while(merged).last().unwrap_or(met))
}

/// Where the branch at `sha` last met `base`.
fn met(root: &Path, base: &str, sha: &str) -> Result<String> {
    git(root, &["merge-base", base, sha]).map_err(|_| {
        format!(
            "git cannot say where this branch last met {base}, which the changelog's gate asks (decision 0110): fetch \
             it, and the whole history in a shallow clone (`git fetch --unshallow origin`)"
        )
        .into()
    })
}

pub(super) fn git(root: &Path, args: &[&str]) -> Result<String> {
    said(Command::new("git").args(args).current_dir(root))
}

/// What `command` prints, or why it failed.
fn said(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        let why = String::from_utf8_lossy(&output.stderr);
        return Err(format!("the changelog's gate cannot tell: {command:?} failed: {}", why.trim()).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_owned())
}

#[cfg(test)]
#[path = "changelog_gate_tests.rs"]
mod tests;
