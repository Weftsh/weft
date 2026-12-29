use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use weft_domain::{CommitNote, RepoRef, RepoToken};
use weft_ports::{
    CommandError, CommandOutcome, CommandRunner, CommandServices, CommandSpec, Fetched, Source, SourceError,
};

use crate::lock;

/// A repository as a set of files, written into the checkout on fetch. Any other repository is missing.
/// Clones share the files, so a test can commit a new version that the next fetch gets.
#[derive(Debug, Clone)]
pub struct FixtureSource {
    repo: String,
    /// Every commit, oldest first.
    commits: Arc<Mutex<Vec<Commit>>>,
    /// While set, every fetch fails as a network that cannot reach the repository's host would.
    unreachable: Arc<AtomicBool>,
    /// The token a private repository is read with: any other, or none, finds nothing, as GitHub answers.
    private: Arc<Mutex<Option<String>>>,
    /// What each commit that says anything of itself says, by its id.
    notes: Arc<Mutex<Vec<(String, CommitNote)>>>,
}

/// A commit's id, and the repository's files in it (path and text).
type Commit = (String, Vec<(String, String)>);

impl FixtureSource {
    pub fn new(repo: &str, files: &[(&str, &str)]) -> Self {
        let source = Self {
            repo: repo.to_owned(),
            commits: Arc::default(),
            unreachable: Arc::default(),
            private: Arc::default(),
            notes: Arc::default(),
        };
        source.commit(files);
        source
    }

    /// Replaces the repository's files, as a new commit on its one branch would, and returns the commit's id.
    pub fn commit(&self, files: &[(&str, &str)]) -> String {
        let mut commits = lock(&self.commits);
        let id = format!("{:040x}", commits.len() + 1);
        let files = files.iter().map(|(p, t)| ((*p).to_owned(), (*t).to_owned())).collect();
        commits.push((id.clone(), files));
        id
    }

    /// Makes the repository private: from now on only `token` reads it.
    pub fn make_private(&self, token: &str) {
        *lock(&self.private) = Some(token.to_owned());
    }

    /// Whether a fetch can reach the repository: a scenario's outage, and its end.
    pub fn reachable(&self, reachable: bool) {
        self.unreachable.store(!reachable, Ordering::SeqCst);
    }

    /// The newest commit's message and author, from now on.
    pub fn note_newest(&self, message: &str, author: &str) {
        let Some(id) = lock(&self.commits).last().map(|(id, _)| id.clone()) else { return };
        lock(&self.notes).push((id, CommitNote::new(message, author)));
    }

    /// The newest files again, as a commit with `id`: the commit a scenario's push names.
    pub fn commit_as(&self, id: &str) {
        let mut commits = lock(&self.commits);
        let files = commits.last().map(|(_, files)| files.clone()).unwrap_or_default();
        commits.push((id.to_owned(), files));
    }
}

impl Source for FixtureSource {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        token: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError> {
        let missing = || SourceError::NotFound(format!("{repo} at {}", commit.unwrap_or(branch)));
        if self.unreachable.load(Ordering::SeqCst) {
            return Err(SourceError::Failed(format!("could not reach the host of {repo}")));
        }
        let readable = match &*lock(&self.private) {
            Some(needed) => token.is_some_and(|t| t.reveal() == needed),
            None => true,
        };
        if repo.to_string() != self.repo || !readable {
            return Err(missing());
        }
        let commits = lock(&self.commits);
        let found = match commit {
            Some(wanted) => commits.iter().find(|(id, _)| id == wanted),
            None => commits.last(),
        };
        let (id, files) = found.ok_or_else(missing)?;
        for (path, text) in files {
            let target = into.join(path);
            let written = target
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&target, text));
            written.map_err(|e| SourceError::Failed(e.to_string()))?;
        }
        let note =
            lock(&self.notes).iter().rev().find(|(noted, _)| noted == id).map(|(_, note)| note.clone());
        Ok(Fetched { commit: id.clone(), note })
    }
}

/// Runs nothing: records each command and answers success, or failure for commands it was told to fail; writes
/// the files it was told a command writes.
#[derive(Debug, Default)]
pub struct ScriptedRunner {
    ran: Mutex<Vec<String>>,
    env: Mutex<Vec<Vec<(String, String)>>>,
    dirs: Mutex<Vec<std::path::PathBuf>>,
    outputs: Mutex<Vec<Option<std::path::PathBuf>>>,
    failing: Mutex<Vec<(String, String)>>,
    homes: Mutex<Vec<Option<std::path::PathBuf>>>,
    writes: Mutex<Vec<(String, String, String)>>,
    toolchains: Mutex<Vec<Vec<std::path::PathBuf>>>,
    programs: Mutex<Vec<Vec<std::path::PathBuf>>>,
    systems: Mutex<Vec<Option<std::path::PathBuf>>>,
    services: Mutex<Vec<Option<CommandServices>>>,
}

impl ScriptedRunner {
    /// Commands containing `needle` fail with `output`.
    pub fn fail_when(&self, needle: &str, output: &str) {
        lock(&self.failing).push((needle.to_owned(), output.to_owned()));
    }

    /// Commands containing `needle` write `text` to `path`, in the folder they run in, as they run.
    pub fn writes_when(&self, needle: &str, path: &str, text: &str) {
        lock(&self.writes).push((needle.to_owned(), path.to_owned(), text.to_owned()));
    }

    /// The home each command was given, in order.
    pub fn homes(&self) -> Vec<Option<std::path::PathBuf>> {
        lock(&self.homes).clone()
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

    /// The toolchain folders each command was given, in order.
    pub fn toolchains(&self) -> Vec<Vec<std::path::PathBuf>> {
        lock(&self.toolchains).clone()
    }

    /// The folders of programs each command was to find first on its `PATH`, in order.
    pub fn programs(&self) -> Vec<Vec<std::path::PathBuf>> {
        lock(&self.programs).clone()
    }

    /// The system each command was to run on in place of the server's, in order.
    pub fn systems(&self) -> Vec<Option<std::path::PathBuf>> {
        lock(&self.systems).clone()
    }

    /// The way each command was given to its app's services, in order.
    pub fn services(&self) -> Vec<Option<CommandServices>> {
        lock(&self.services).clone()
    }

    /// The log each command was to print to, in order.
    pub fn outputs(&self) -> Vec<Option<std::path::PathBuf>> {
        lock(&self.outputs).clone()
    }
}

impl CommandRunner for ScriptedRunner {
    fn run(&self, spec: &CommandSpec<'_>) -> Result<CommandOutcome, CommandError> {
        lock(&self.ran).push(spec.command.to_owned());
        lock(&self.env).push(spec.env.to_vec());
        lock(&self.dirs).push(spec.dir.to_path_buf());
        lock(&self.outputs).push(spec.output.map(std::path::Path::to_path_buf));
        lock(&self.homes).push(spec.home.map(std::path::Path::to_path_buf));
        lock(&self.toolchains).push(spec.toolchain.to_vec());
        lock(&self.programs).push(spec.programs.to_vec());
        lock(&self.systems).push(spec.system_root.map(std::path::Path::to_path_buf));
        lock(&self.services).push(spec.services.cloned());
        let writes = lock(&self.writes).clone();
        for (_, path, text) in writes.iter().filter(|(needle, _, _)| spec.command.contains(needle.as_str())) {
            let file = spec.dir.join(path);
            let written = file
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&file, text));
            written.map_err(|e| CommandError {
                command: spec.command.to_owned(),
                reason: format!("{}: {e}", file.display()),
            })?;
        }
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
