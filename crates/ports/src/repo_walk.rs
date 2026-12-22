//! The one walk over a folder of a checkout. What is there is the repository's word, or that of the build that ran in it:
//! more files than a build could read, or a link back to a folder above it, which makes a tree with no end (two such
//! links in one folder make 2^40 of them before the system stops following). So the walk is held to a number of names
//! and a depth, and says which it passed; its caller fails the deploy in its own words.

use crate::config::RepoFiles;

/// How much of a folder is read before the walk gives up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalkLimits {
    /// The most files, with the names still to look at.
    pub files: usize,
    /// The most folders on the way to a file.
    pub deep: usize,
}

/// The limit a folder is past.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PastLimit {
    Files,
    Deep,
}

/// What the walk does with a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Met {
    /// Takes it, or everything in it when it is a folder.
    LookIn,
    /// Takes it as it is, a folder or not.
    Take,
    Skip,
}

/// Every file under `folder`, by its path from there, a folder's files where the folder is listed. `met` judges each
/// name before it is looked at.
pub fn walk_repo(
    files: &dyn RepoFiles,
    folder: &str,
    limits: WalkLimits,
    met: impl Fn(&str) -> Met,
) -> Result<Vec<String>, PastLimit> {
    let mut found = Vec::new();
    // The paths still to look at, the next one last.
    let mut left: Vec<String> = files.list(folder);
    left.reverse();
    while let Some(path) = left.pop() {
        let name = path.rsplit('/').next().unwrap_or(&path);
        let inside = match met(name) {
            Met::Skip => continue,
            Met::Take => Vec::new(),
            Met::LookIn => files.list(&format!("{folder}/{path}")),
        };
        if inside.is_empty() {
            found.push(path);
        } else if path.split('/').count() >= limits.deep {
            return Err(PastLimit::Deep);
        } else {
            left.extend(inside.iter().rev().map(|name| format!("{path}/{name}")));
        }
        if found.len() + left.len() > limits.files {
            return Err(PastLimit::Files);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A checkout whose folders all hold `names`, those without a dot in them folders again, for ever. Counts its lists.
    struct Endless(&'static [&'static str], Cell<usize>);

    impl RepoFiles for Endless {
        fn read(&self, _: &str) -> Option<Vec<u8>> {
            None
        }

        fn exists(&self, _: &str) -> bool {
            true
        }

        fn list(&self, dir: &str) -> Vec<String> {
            self.1.set(self.1.get() + 1);
            let file = dir.rsplit('/').next().is_some_and(|name| name.contains('.'));
            if file { Vec::new() } else { self.0.iter().map(|name| (*name).to_owned()).collect() }
        }
    }

    fn walk(names: &'static [&'static str], limits: WalkLimits) -> (Result<Vec<String>, PastLimit>, usize) {
        let files = Endless(names, Cell::new(0));
        let met = |name: &str| if name == "skipped" { Met::Skip } else { Met::LookIn };
        (walk_repo(&files, "top", limits, met), files.1.get())
    }

    #[test]
    fn a_folder_that_leads_back_into_itself_ends_at_the_depth_it_is_held_to() {
        let (walked, listed) = walk(&["again", "back", "a.js"], WalkLimits { files: 1_000, deep: 8 });
        assert_eq!(walked, Err(PastLimit::Deep));
        assert!(listed < 20, "{listed} folders listed");
    }

    #[test]
    fn a_folder_of_more_files_than_it_may_read_ends_there() {
        let (walked, listed) = walk(&["a.js", "b.js", "again"], WalkLimits { files: 100, deep: usize::MAX });
        assert_eq!(walked, Err(PastLimit::Files));
        assert!(listed <= 201, "{listed} folders listed");
    }

    #[test]
    fn takes_every_file_in_the_order_it_is_listed_up_to_both_limits() {
        let (walked, _) = walk(&["a.js", "b.js", "skipped"], WalkLimits { files: 3, deep: 1 });
        assert_eq!(walked, Ok(vec!["a.js".to_owned(), "b.js".to_owned()]));
    }

    /// A function in a folder, a folder two deep and a file: what a build output's `functions/` looks like.
    struct Output;

    impl RepoFiles for Output {
        fn read(&self, _: &str) -> Option<Vec<u8>> {
            None
        }

        fn exists(&self, _: &str) -> bool {
            true
        }

        fn list(&self, dir: &str) -> Vec<String> {
            let names: &[&str] = match dir {
                "top" => &["a", "b.js"],
                "top/a" => &["deep", "fn.func"],
                "top/a/deep" => &["x.js"],
                "top/a/fn.func" => &["index.js"],
                _ => &[],
            };
            names.iter().map(|name| (*name).to_owned()).collect()
        }
    }

    #[test]
    fn takes_a_folder_as_it_is_where_its_name_says_to() {
        let met = |name: &str| if name.ends_with(".func") { Met::Take } else { Met::LookIn };
        let walked = walk_repo(&Output, "top", WalkLimits { files: 3, deep: 3 }, met);
        assert_eq!(walked, Ok(["a/deep/x.js", "a/fn.func", "b.js"].map(str::to_owned).to_vec()));
    }
}
