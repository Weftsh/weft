//! Which files only tests build, for every check that holds a test to something. A file's name does not say it: twice a
//! check went by one, and a test under another name was read as what ships (#1278, #2392). The `mod` that names the file
//! does, as it does for the compiler.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::Result;
use crate::unnamed_files::{Module, found_without_a_mod, modules};

/// The files that only tests build, and those that nothing does.
pub(crate) struct TestFiles {
    alone: HashSet<String>,
    unnamed: Vec<String>,
}

impl TestFiles {
    /// Those among `files`, by what the Rust files of them say.
    pub(crate) fn of(root: &Path, files: &[String]) -> Result<Self> {
        let rust: Vec<&str> = files.iter().map(String::as_str).filter(|file| file.ends_with(".rs")).collect();
        let read = |file: &str| std::fs::read_to_string(root.join(file)).ok();
        // Side by side, as every check that asks waits for this: one after the other it is half a second.
        let at_once = std::thread::available_parallelism().map_or(1, usize::from);
        let sources = std::thread::scope(|threads| {
            let parts: Vec<_> = rust
                .chunks(rust.len().div_ceil(at_once).max(1))
                .map(|part| {
                    let read = &read;
                    threads.spawn(move || {
                        part.iter()
                            .filter_map(|file| Some((*file, modules(&read(file)?))))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            parts
                .into_iter()
                .map(std::thread::ScopedJoinHandle::join)
                .collect::<std::result::Result<Vec<_>, _>>()
        });
        let sources = sources.map_err(|_| "the look for the files that only tests build stopped short")?;
        Ok(Self::among(&sources.into_iter().flatten().collect::<Vec<_>>()))
    }

    /// Those of `sources`, each with the modules it names. What ships is reached from a file that cargo finds itself, or
    /// that nothing names, by a `mod` that ships in one that does: so one `mod` without `#[cfg(test)]` is enough, and
    /// what test files alone name is one too, however deep.
    pub(crate) fn among(sources: &[(&str, Vec<Module>)]) -> Self {
        let there: HashSet<&str> = sources.iter().map(|(file, _)| *file).collect();
        let mut named = HashSet::new();
        let mut ships_with: HashMap<&str, Vec<&str>> = HashMap::new();
        for (file, modules) in sources {
            for module in modules {
                let Some(names) = module.file(file, &there) else { continue };
                named.insert(names);
                if !module.for_tests {
                    ships_with.entry(file).or_default().push(names);
                }
            }
        }
        let of_no_mod: Vec<&str> =
            sources.iter().map(|(file, _)| *file).filter(|file| !named.contains(file)).collect();
        let roots = there.iter().copied().filter(|file| found_without_a_mod(file));
        let mut next: Vec<&str> =
            roots.chain(of_no_mod.iter().copied()).filter(|file| !of_tests_by_place(file)).collect();
        let mut ships = HashSet::new();
        while let Some(file) = next.pop() {
            if ships.insert(file) {
                next.extend(ships_with.get(file).into_iter().flatten());
            }
        }
        let unnamed = of_no_mod.into_iter().filter(|file| !found_without_a_mod(file)).map(str::to_owned);
        Self {
            alone: there.difference(&ships).map(|file| (*file).to_owned()).collect(),
            unnamed: unnamed.collect(),
        }
    }

    #[cfg(test)]
    pub(crate) fn these(files: &[&str]) -> Self {
        Self { alone: files.iter().map(|file| (*file).to_owned()).collect(), unnamed: Vec::new() }
    }

    pub(crate) fn has(&self, file: &str) -> bool {
        self.alone.contains(file)
    }

    /// The Rust files that neither a `mod` names nor cargo finds in a crate's `src`, in the order they were given.
    pub(crate) fn unnamed(&self) -> &[String] {
        &self.unnamed
    }
}

/// What no `#[cfg(test)] mod` names: a crate's `tests/`, whose files cargo finds itself, and the crates that only tests
/// use.
fn of_tests_by_place(file: &str) -> bool {
    file.starts_with("crates/testkit/src/")
        || file.starts_with("crates/features/src/")
        || file.split_once("/tests/").is_some_and(|(before, _)| !before.split('/').any(|part| part == "src"))
}

#[cfg(test)]
#[path = "only_tests_build_tests.rs"]
mod tests;
