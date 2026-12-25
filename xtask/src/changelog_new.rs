//! `tools/walk.sh new <from> <to>`: what was merged between two commits and gives users something, with what tries it,
//! as the commits say (`changelog_walk.rs`). What a person has to try by hand before a release comes first.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::gate::{git, notes};
use super::walk::{Commit, Steps, commits, plain, read};
use crate::Result;

const GROUPS: [&str; 4] = [
    "To try by hand: no machine can",
    "To try by hand: nothing says what tries it",
    "To try by hand: its step of the walk is gone",
    "Walked",
];

/// Prints the list.
pub(crate) fn list(root: &Path, from: Option<&str>, to: Option<&str>) -> Result {
    let (Some(from), Some(to)) = (from, to) else {
        return Err("tools/walk.sh new <from> <to>: name two commits, as in `new v0.1.12 origin/main`".into());
    };
    print!("{}", told(root, from, to)?);
    Ok(())
}

fn told(root: &Path, from: &str, to: &str) -> Result<String> {
    let (since, until) = (known(root, from)?, known(root, to)?);
    // Asked of all of it first, since this refuses a clone too shallow to tell.
    notes(root, &since, &until, None)?;
    let commits = commits(root, &since, &until)?;
    let merged = merged(&commits, &until);
    let gone = taken_back(&commits, &merged);
    let mut steps = Steps::of(root);
    let mut groups: [Vec<String>; 4] = Default::default();
    for Merged { head, own } in &merged {
        let mut noted = own.iter().filter(|commit| commit.message.lines().any(is_note)).peekable();
        if noted.peek().is_none() || noted.all(|commit| gone.contains(commit.id.as_str())) {
            continue;
        }
        let Some(before) = head.parents.first() else { continue };
        let notes = notes(root, before, head.parents.get(1).unwrap_or(&head.id), Some(&since))?;
        if notes.is_empty() {
            continue;
        }
        // Read as it was merged: a line that was wrong then, and put right, says nothing now.
        let said = read(own.iter().copied(), &mut steps, &head.id)?;
        let (mut lost, mut walked) = (Vec::new(), Vec::new());
        for name in said.steps.into_iter().chain(said.wrong.into_iter().map(|(name, _)| name)) {
            match steps.lacks(&until, &name)? {
                Some(why) => lost.push(format!("  gone: {name} ({why})\n")),
                None => walked.push(format!("  walked: {name}\n")),
            }
        }
        let [by_hand, unsaid, stale, tried] = &mut groups;
        let group = if !said.reasons.is_empty() {
            by_hand
        } else if !lost.is_empty() {
            stale
        } else if walked.is_empty() {
            unsaid
        } else {
            tried
        };
        let entries = notes.lines().map(|note| format!("  - {note}\n"));
        let reasons = said.reasons.iter().map(|why| format!("  not walked: {why}\n"));
        let lines = entries.chain(reasons).chain(lost).chain(walked);
        group.push(format!("- {}\n{}", title(head), lines.collect::<String>()));
    }
    let mut text = format!("What {from}..{to} gives users, and what tries it\n");
    for (name, group) in GROUPS.iter().zip(&groups) {
        text.push_str(&format!("\n## {name} ({})\n", group.len()));
        if !group.is_empty() {
            text.push_str(&format!("\n{}", group.concat()));
        }
    }
    Ok(text)
}

fn known(root: &Path, name: &str) -> Result<String> {
    git(root, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{name}^{{commit}}")])
        .map_err(|_| format!("git has no commit {name} here: fetch it first").into())
}

fn is_note(line: &str) -> bool {
    line.starts_with("Changelog:")
}

/// What one commit on the first-parent line brought: itself, or all that a merge joined to it.
struct Merged<'c> {
    head: &'c Commit,
    own: Vec<&'c Commit>,
}

/// The first-parent line of `to` among `commits`, oldest first.
fn merged<'c>(commits: &'c [Commit], to: &str) -> Vec<Merged<'c>> {
    let by_id: HashMap<&str, &Commit> = commits.iter().map(|commit| (commit.id.as_str(), commit)).collect();
    let next = |commit: &&'c Commit| by_id.get(commit.parents.first()?.as_str()).copied();
    let mut line: Vec<&Commit> = std::iter::successors(by_id.get(to).copied(), next).collect();
    line.reverse();
    // The oldest that reaches a commit is the one that brought it.
    let mut taken: HashSet<&str> = HashSet::new();
    let mut all = Vec::new();
    for head in line {
        let mut own = HashSet::new();
        let mut open: Vec<&str> = head.parents.iter().skip(1).map(String::as_str).collect();
        while let Some(id) = open.pop() {
            // One that `from` has already, as the `main` a pull request merged, ends its own way back and no other.
            let Some(commit) = by_id.get(id) else { continue };
            if taken.insert(&commit.id) {
                own.insert(commit.id.as_str());
                open.extend(commit.parents.iter().map(String::as_str));
            }
        }
        taken.insert(&head.id);
        if head.parents.len() < 2 {
            own.insert(&head.id);
        }
        let own = commits.iter().filter(|commit| own.contains(commit.id.as_str())).collect();
        all.push(Merged { head, own });
    }
    all
}

/// The commits that a later one reverted, or the merge that brought them, unless that was reverted in turn.
fn taken_back<'c>(commits: &'c [Commit], merged: &[Merged<'c>]) -> HashSet<&'c str> {
    let heads: HashMap<&str, &Merged<'_>> =
        merged.iter().map(|merged| (merged.head.id.as_str(), merged)).collect();
    let ids: HashSet<&str> = commits.iter().map(|commit| commit.id.as_str()).collect();
    let mut gone = HashSet::new();
    for commit in commits.iter().rev().collect::<Vec<_>>() {
        if gone.contains(commit.id.as_str()) {
            continue;
        }
        for line in commit.message.lines() {
            let Some(rest) = line.strip_prefix("This reverts commit ") else { continue };
            let end = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len());
            let Some(id) = rest.get(..end).and_then(|id| ids.get(id)) else { continue };
            gone.insert(*id);
            gone.extend(heads.get(id).iter().flat_map(|merged| &merged.own).map(|own| own.id.as_str()));
        }
    }
    gone
}

/// `#12 <title>` for a pull request GitHub merged, and else the commit with its first line.
fn title(head: &Commit) -> String {
    let mut lines = head.message.lines().map(plain).filter(|line| !line.is_empty());
    let subject = lines.next().unwrap_or_default();
    let number = subject.strip_prefix("Merge pull request #").and_then(|rest| rest.split_once(' '));
    match (number, lines.next()) {
        (Some((number, _)), Some(title)) => format!("#{number} {title}"),
        _ => format!("{} {subject}", head.id.get(..10).unwrap_or(&head.id)),
    }
}

#[cfg(test)]
#[path = "changelog_new_tests.rs"]
mod tests;
