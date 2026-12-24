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

    /// The names of those there now that this run made.
    pub(crate) fn left(&self) -> Vec<String> {
        named(&self.base).into_iter().filter(|name| !self.before.contains(name)).collect()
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
        assert_eq!(folders.left(), [folder(0)]);
    }
}
