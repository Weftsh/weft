//! What tries what a change gives users (decision 0237): beside its `Changelog:` note, one of the change's own commits
//! names the step of the walk that does, or why no machine can, each on a line of its own:
//!
//! ```text
//! Walk: <area>: <step>
//! Not walked: <why a machine cannot>
//! ```
//!
//! A step is named as `tools/walk/areas/<area>.mjs` has it, `${...}` and all: nothing is run to know its name.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use super::gate::git;
use super::push::Refused;
use crate::Result;
use crate::walk_areas::{AREAS, named};

/// A commit as git's log has it.
#[derive(Debug)]
pub(super) struct Commit {
    pub(super) id: String,
    pub(super) parents: Vec<String>,
    pub(super) message: String,
}

/// The commits `to` has and `from` does not, a commit always after those it is made of.
pub(super) fn commits(root: &Path, from: &str, to: &str) -> Result<Vec<Commit>> {
    let range = format!("{from}..{to}");
    let log = git(root, &["log", "-z", "--reverse", "--topo-order", "--format=%H %P%n%B", &range, "--"])?;
    let commit = |entry: &str| {
        let (ids, message) = entry.split_once('\n')?;
        let mut ids = ids.split_whitespace().map(str::to_owned);
        Some(Commit { id: ids.next()?, parents: ids.collect(), message: message.to_owned() })
    };
    Ok(log.split('\0').filter_map(commit).collect())
}

/// What a change's commits say of the walk.
#[derive(Debug, Default)]
pub(super) struct Said {
    /// Why no machine can try it.
    pub(super) reasons: Vec<String>,
    /// The `<area>: <step>` of each line that names a step.
    pub(super) steps: Vec<String>,
    /// The same of each that names none, with what is wrong, and that no newer commit put right.
    pub(super) wrong: Vec<(String, String)>,
}

/// Reads the lines of a change's `commits`, whose steps are those of the commit `at`. A merge that brought in what is not
/// the change's own, as `main`, is not read.
pub(super) fn read<'c>(
    commits: impl IntoIterator<Item = &'c Commit>,
    steps: &mut Steps<'_>,
    at: &str,
) -> Result<Said> {
    let commits: Vec<&Commit> = commits.into_iter().collect();
    let own: HashSet<&str> = commits.iter().map(|commit| commit.id.as_str()).collect();
    let mut said = Said::default();
    for commit in commits {
        if commit.parents.iter().skip(1).any(|parent| !own.contains(parent.as_str())) {
            continue;
        }
        let mut wrong = Vec::new();
        let mut right = false;
        for line in commit.message.lines() {
            if let Some(why) = line.strip_prefix("Not walked:").map(plain).filter(|why| !why.is_empty()) {
                right = true;
                add(&mut said.reasons, why);
            } else if let Some(name) = line.strip_prefix("Walk:").map(plain) {
                match steps.lacks(at, &name)? {
                    Some(why) => wrong.push((name, why)),
                    None => {
                        right = true;
                        add(&mut said.steps, name);
                    }
                }
            }
        }
        if right {
            said.wrong.clear();
        }
        said.wrong.extend(wrong);
    }
    Ok(said)
}

fn add(to: &mut Vec<String>, text: String) {
    if !to.contains(&text) {
        to.push(text);
    }
}

/// `text` from a commit, on one line and with nothing in it that a terminal would obey.
pub(super) fn plain(text: &str) -> String {
    text.replace(char::is_control, " ").trim().to_owned()
}

/// The steps of the walk as its files have them, at any commit; each file is read once.
pub(super) struct Steps<'a> {
    root: &'a Path,
    areas: BTreeMap<String, Vec<String>>,
    files: BTreeMap<String, String>,
}

impl<'a> Steps<'a> {
    pub(super) fn of(root: &'a Path) -> Self {
        Self { root, areas: BTreeMap::new(), files: BTreeMap::new() }
    }

    /// Why `name`, an `<area>: <step>`, is no step at the commit `at`; `None` when it is one.
    pub(super) fn lacks(&mut self, at: &str, name: &str) -> Result<Option<String>> {
        let (area, step) = name.split_once(':').map_or((name, ""), |(area, step)| (area.trim(), step.trim()));
        if !self.areas(at)?.iter().any(|known| known == area) {
            return Ok(Some(format!("there is no area `{area}` in {AREAS}")));
        }
        if step.is_empty() {
            return Ok(Some(format!("it names the area `{area}` and no step of it")));
        }
        let file = format!("{AREAS}{area}.mjs");
        Ok((!has_step(self.file(&format!("{at}:{file}"))?, step))
            .then(|| format!("{file} has no step `{step}`")))
    }

    fn areas(&mut self, at: &str) -> Result<&[String]> {
        if !self.areas.contains_key(at) {
            let files = git(self.root, &["ls-tree", "--name-only", at, "--", AREAS])?;
            let names = files.lines().filter_map(named).map(str::to_owned).collect();
            self.areas.insert(at.to_owned(), names);
        }
        Ok(self.areas.get(at).map_or(&[], Vec::as_slice))
    }

    fn file(&mut self, name: &str) -> Result<&str> {
        if !self.files.contains_key(name) {
            let text = git(self.root, &["show", name])?;
            self.files.insert(name.to_owned(), text);
        }
        Ok(self.files.get(name).map_or("", String::as_str))
    }
}

/// Whether `step` stands in `text` as the whole first argument of a call, in quotes of any kind.
fn has_step(text: &str, step: &str) -> bool {
    ['"', '\'', '`']
        .into_iter()
        .any(|quote| !ends_within(step, quote) && text.contains(&format!("({quote}{step}{quote},")))
}

/// Whether a text in `quote`s that begins with `step` ends before the whole of it, or goes on after it.
fn ends_within(step: &str, quote: char) -> bool {
    let mut escaped = false;
    for c in step.chars() {
        if c == quote && !escaped {
            return true;
        }
        escaped = c == '\\' && !escaped;
    }
    escaped
}

/// Refuses a change that gives users `notes`, one a line, and whose own commits, those `own` has and `before` does not,
/// do not say what tries them: a step the commit `at` has.
pub(super) fn hold(root: &Path, (before, own): (&str, &str), at: &str, notes: &str) -> Result {
    let said = read(&commits(root, before, own)?, &mut Steps::of(root), at)?;
    if !said.wrong.is_empty() {
        let each: Vec<String> =
            said.wrong.iter().map(|(name, why)| format!("`Walk: {name}`: {why}")).collect();
        return Err(Refused(format!(
            "{}\nA newer commit with a line that is right puts it right. {FORMS}",
            each.join("\n")
        ))
        .into());
    }
    if !said.steps.is_empty() || !said.reasons.is_empty() {
        return Ok(());
    }
    let more = match notes.lines().count() {
        0 | 1 => String::new(),
        n => format!(" (and {} more)", n - 1),
    };
    let first = notes.lines().next().unwrap_or_default();
    Err(Refused(format!(
        "this change says \"{first}\"{more}, and none of its own commits says which step of the walk tries it, or why \
         no machine can (decision 0237). {FORMS}"
    ))
    .into())
}

const FORMS: &str = "Say it in the message of any commit of the change, on one line that starts as one of these:
  Walk: <area>: <step>                a step in tools/walk/areas/<area>.mjs: the text between its quotes, as it stands
  Not walked: <why a machine cannot>
One more commit is enough:
  git commit --allow-empty -m 'Walk: <area>: <step>'";

#[cfg(test)]
#[path = "changelog_walk_tests.rs"]
mod tests;
