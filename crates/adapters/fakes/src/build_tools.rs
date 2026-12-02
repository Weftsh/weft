use std::path::Path;
use std::sync::{Arc, Mutex};

use weft_domain::RepoRef;
use weft_ports::{CommandError, CommandOutcome, CommandRunner, CommandSpec, Source, SourceError};

use crate::lock;

/// A repository as a set of files, written into the checkout on fetch. Any other repository is missing.
/// Clones share the files, so a test can commit a new version that the next fetch gets.
#[derive(Debug, Clone)]
pub struct FixtureSource {
    repo: String,
    files: Arc<Mutex<Vec<(String, String)>>>,
}

impl FixtureSource {
    pub fn new(repo: &str, files: &[(&str, &str)]) -> Self {
        let source = Self { repo: repo.to_owned(), files: Arc::default() };
        source.commit(files);
        source
    }

    /// Replaces the repository's files, as a new commit would.
    pub fn commit(&self, files: &[(&str, &str)]) {
        *lock(&self.files) = files.iter().map(|(p, t)| ((*p).to_owned(), (*t).to_owned())).collect();
    }
}

impl Source for FixtureSource {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        _commit: Option<&str>,
        into: &Path,
    ) -> Result<(), SourceError> {
        if repo.to_string() != self.repo {
            return Err(SourceError::NotFound(format!("{repo} at {branch}")));
        }
        for (path, text) in lock(&self.files).iter() {
            let target = into.join(path);
            let written = target
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&target, text));
            written.map_err(|e| SourceError::Failed(e.to_string()))?;
        }
        Ok(())
    }
}

/// Runs nothing: records each command and answers success, or failure for commands it was told to fail.
#[derive(Debug, Default)]
pub struct ScriptedRunner {
    ran: Mutex<Vec<String>>,
    env: Mutex<Vec<Vec<(String, String)>>>,
    dirs: Mutex<Vec<std::path::PathBuf>>,
    failing: Mutex<Vec<(String, String)>>,
}

impl ScriptedRunner {
    /// Commands containing `needle` fail with `output`.
    pub fn fail_when(&self, needle: &str, output: &str) {
        lock(&self.failing).push((needle.to_owned(), output.to_owned()));
    }

    /// Every command run so far, in order.
    pub fn ran(&self) -> Vec<String> {
        lock(&self.ran).clone()
    }

    /// The environment each command ran with, in order.
    pub fn env(&self) -> Vec<Vec<(String, String)>> {
        lock(&self.env).clone()
    }

    /// The directory each command ran in, in order.
    pub fn dirs(&self) -> Vec<std::path::PathBuf> {
        lock(&self.dirs).clone()
    }
}

impl CommandRunner for ScriptedRunner {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        lock(&self.ran).push(spec.command.to_owned());
        lock(&self.env).push(spec.env.to_vec());
        lock(&self.dirs).push(spec.dir.to_path_buf());
        let failure =
            lock(&self.failing).iter().find(|(needle, _)| spec.command.contains(needle.as_str())).cloned();
        Ok(match failure {
            Some((_, output)) => {
                CommandOutcome { succeeded: false, exit_code: Some(1), timed_out: false, output_tail: output }
            }
            None => CommandOutcome {
                succeeded: true,
                exit_code: Some(0),
                timed_out: false,
                output_tail: String::new(),
            },
        })
    }
}
