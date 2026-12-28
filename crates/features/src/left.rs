//! The folders of agents that the scenarios of this run left behind, told apart from those of a run that was killed: the
//! machine gives a process id again, and a folder's name holds the id of the process that made it.

use std::path::{Path, PathBuf};

pub(crate) struct AgentFolders {
    base: PathBuf,
    /// What was there before the run and could not be taken away: no scenario gets a folder by such a name.
    before: Vec<String>,
}

impl AgentFolders {
    /// Takes away what is in `base` under the names this process's agents get, before any has started: one that is there
    /// later under such a name is then this run's own.
    pub(crate) fn cleared(base: &Path) -> Self {
        for name in named(base) {
            let _ = std::fs::remove_dir_all(base.join(name));
        }
        Self { base: base.to_owned(), before: named(base) }
    }

    /// Those there now that this run made, each with what is in it, which tells who made it again.
    pub(crate) fn left(&self) -> Vec<String> {
        let left = named(&self.base).into_iter().filter(|name| !self.before.contains(name));
        left.map(|name| format!("{name} (holds {})", held(&self.base.join(&name)))).collect()
    }
}

/// How many of a folder's files are named: the first few say whose they are.
const MOST_NAMED: usize = 20;

/// What is in `folder`: its files and its empty folders, by their paths in it.
fn held(folder: &Path) -> String {
    let (mut found, mut to_look) = (Vec::new(), vec![folder.to_owned()]);
    while let Some(dir) = to_look.pop() {
        // One going meanwhile, or that cannot be read, is named with why.
        let entries: Vec<_> = match std::fs::read_dir(&dir) {
            Ok(entries) => entries.filter_map(Result::ok).collect(),
            Err(error) => {
                found.push(format!("{}: {error}", dir.display()));
                continue;
            }
        };
        if entries.is_empty() && dir != folder {
            found.push(format!("{}/", dir.strip_prefix(folder).unwrap().display()));
        }
        for entry in entries {
            // A link is named and not followed.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                to_look.push(entry.path());
            } else {
                found.push(entry.path().strip_prefix(folder).unwrap().display().to_string());
            }
        }
    }
    found.sort();
    let more = found.len().saturating_sub(MOST_NAMED);
    found.truncate(MOST_NAMED);
    match (found.is_empty(), more) {
        (true, _) => "nothing".to_owned(),
        (false, 0) => found.join(", "),
        (false, more) => format!("{} and {more} more", found.join(", ")),
    }
}

fn named(base: &Path) -> Vec<String> {
    let mark = format!("weft-features-agent-{}-", std::process::id());
    let entries = std::fs::read_dir(base).unwrap().filter_map(Result::ok);
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    names.filter(|name| name.starts_with(&mark)).collect()
}

#[cfg(test)]
mod tests {
    use weft_testkit::TempDir;

    use super::*;

    #[test]
    fn names_what_this_run_left_and_nothing_a_killed_run_with_the_same_id_did() {
        let base = TempDir::new("features-left");
        let folder = |n: u32| format!("weft-features-agent-{}-{n}", std::process::id());
        std::fs::create_dir(base.path().join(folder(0))).unwrap();
        std::fs::write(base.path().join(folder(0)).join("apps.json"), "{}").unwrap();
        // A file, which removing a folder never takes away.
        std::fs::write(base.path().join(folder(1)), "").unwrap();
        let folders = AgentFolders::cleared(base.path());
        assert_eq!(folders.left(), Vec::<String>::new());
        // A scenario of this run gets the first name again, as it is free, and leaves its folder.
        std::fs::create_dir(base.path().join(folder(0))).unwrap();
        assert_eq!(folders.left(), [format!("{} (holds nothing)", folder(0))]);
    }

    #[test]
    fn says_what_is_in_a_folder_left_behind() {
        let base = TempDir::new("features-left-holds");
        let folders = AgentFolders::cleared(base.path());
        let name = format!("weft-features-agent-{}-338", std::process::id());
        let folder = base.path().join(&name);
        std::fs::create_dir_all(folder.join("keeping/prj_1")).unwrap();
        std::fs::create_dir_all(folder.join("runs")).unwrap();
        std::fs::write(folder.join("keeping/prj_1/rev_1.json"), "{}").unwrap();
        assert_eq!(folders.left(), [format!("{name} (holds keeping/prj_1/rev_1.json, runs/)")]);
        for n in 0..30 {
            std::fs::write(folder.join(format!("runs/{n:02}.log")), "").unwrap();
        }
        let left = folders.left().remove(0);
        assert!(left.contains("runs/18.log and 11 more"), "{left}");
    }
}
