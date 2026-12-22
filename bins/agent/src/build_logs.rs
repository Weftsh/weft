//! Builds' logs on their way to the control plane (decision 0053). The command runner adds what each build
//! command prints to a file beside the build, `<data>/builds/<project>/<revision>.build.log`; the thread that
//! sends the apps' output sends that file's new lines too, as the process `build`, redacted with the build's
//! variables, while the build runs and until all of it has gone once it has ended.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use weft_application::{redact, secrets};
use weft_contracts::AgentLogLine;
use weft_os::output;
use weft_ports::BUILD_PROCESS;

#[derive(Debug, Default)]
pub(crate) struct BuildLogs {
    /// Each build whose log is still being sent, by `build:<project>.<revision>`.
    building: Mutex<BTreeMap<String, Building>>,
}

struct Building {
    project: String,
    revision: String,
    /// The process its lines are sent as: `build`, or a run's `run:<id>` (decision 0083).
    process: String,
    path: PathBuf,
    env: BTreeMap<String, String>,
    finished: bool,
}

/// The names of its variables alone: their values are secrets, which are taken out of what its log sends.
impl std::fmt::Debug for Building {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { project, revision, process, path, env, finished } = self;
        f.debug_struct("Building")
            .field("project", project)
            .field("revision", revision)
            .field("process", process)
            .field("path", path)
            .field("env", &env.keys().collect::<Vec<_>>())
            .field("finished", finished)
            .finish()
    }
}

/// New lines from the builds' logs, how far each log they reach once sent, and the builds whose logs will all
/// have gone then.
#[derive(Debug, Default)]
pub(crate) struct BuildLines {
    pub(crate) lines: Vec<AgentLogLine>,
    pub(crate) reached: BTreeMap<String, u64>,
    /// How far each build's log reaches once this many of the lines have been sent, in that order.
    pub(crate) ends: Vec<(usize, String, u64)>,
    pub(crate) done: Vec<String>,
}

/// What a build's log goes by in what the agent has sent: never a process's id, which has no `:`.
pub(crate) fn key(project: &str, revision: &str) -> String {
    format!("build:{project}.{revision}")
}

/// Where each of `text`'s lines ends in the file it was read from byte `from` of, given where the read ended. Nothing
/// where its bytes were not all text, whose places in the file are then not known: how far such a read reached is known
/// at its end alone; nor where some of what waited had to go (`weft_os::output`).
pub(crate) fn line_ends(text: &str, from: u64, next: u64) -> Option<impl Iterator<Item = u64> + '_> {
    // A file shorter than `from` was started again, and read from its start.
    let start = if next < from { 0 } else { from };
    (next.checked_sub(start) == Some(text.len() as u64)).then(|| {
        text.split_inclusive('\n').scan(start, |at, line| {
            *at += line.len() as u64;
            Some(*at)
        })
    })
}

/// What a process of `project`'s `revision` printed, as the lines the control plane is sent, with the values of its
/// variables taken out: the one way anything an app or a build prints leaves this server.
pub(crate) fn lines<'a>(
    text: &'a str,
    (project, revision, process): (&'a str, &'a str, &'a str),
    env: &'a BTreeMap<String, String>,
    at: u64,
) -> impl Iterator<Item = AgentLogLine> + 'a {
    text.lines().map(move |line| AgentLogLine {
        project: project.to_owned(),
        revision: revision.to_owned(),
        process: process.to_owned(),
        at,
        text: redact(line, secrets(env)),
    })
}

impl BuildLogs {
    /// A build starting: its log, started afresh, to be sent as it grows. A build run again (its job retried
    /// here) starts its log again; what the control plane has of the first run stays there.
    pub(crate) fn start(
        &self,
        data_dir: &Path,
        project: &str,
        revision: &str,
        env: &BTreeMap<String, String>,
    ) -> Result<PathBuf, String> {
        let path = data_dir.join("builds").join(project).join(format!("{revision}.build.log"));
        self.started(&path, key(project, revision), (project, revision, BUILD_PROCESS), env)?;
        Ok(path)
    }

    /// A run starting (decision 0083): its log at `path`, sent as `process` as it grows, as a build's is, and
    /// known by its process.
    pub(crate) fn start_as(
        &self,
        path: &Path,
        project: &str,
        revision: &str,
        process: &str,
        env: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        self.started(path, process.to_owned(), (project, revision, process), env)
    }

    /// A cron's command starting (decision 0095): its log at `path`, sent as `process` as it grows, and known by
    /// `key`, since two crons' commands can run at once.
    pub(crate) fn start_keyed(
        &self,
        path: &Path,
        key: &str,
        (project, revision, process): (&str, &str, &str),
        env: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        self.started(path, key.to_owned(), (project, revision, process), env)
    }

    fn started(
        &self,
        path: &Path,
        key: String,
        (project, revision, process): (&str, &str, &str),
        env: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let made =
            path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, ""));
        made.map_err(|e| format!("cannot start the log at {}: {e}", path.display()))?;
        let building = Building {
            project: project.to_owned(),
            revision: revision.to_owned(),
            process: process.to_owned(),
            path: path.to_path_buf(),
            env: env.clone(),
            finished: false,
        };
        self.lock().insert(key, building);
        Ok(())
    }

    /// A build that has ended: its log grows no more, and is forgotten once all of it has been sent.
    pub(crate) fn finish(&self, project: &str, revision: &str) {
        self.finish_as(&key(project, revision));
    }

    /// A log that has ended, by what it is known by: a build's key, a run's process, or a cron's key.
    pub(crate) fn finish_as(&self, key: &str) {
        if let Some(building) = self.lock().get_mut(key) {
            building.finished = true;
        }
    }

    /// Every build log's lines from where `sent` says it was sent to, whole lines only, redacted.
    pub(crate) fn collect(&self, sent: &BTreeMap<String, u64>, now_ms: u64) -> BuildLines {
        let mut collected = BuildLines::default();
        for (key, building) in self.lock().iter() {
            let from = sent.get(key).copied().unwrap_or(0);
            let (text, next) = output::read(&building.path, from);
            let of = (building.project.as_str(), building.revision.as_str(), building.process.as_str());
            let mut ends = line_ends(&text, from, next);
            for line in lines(&text, of, &building.env, now_ms) {
                collected.lines.push(line);
                if let Some(end) = ends.as_mut().and_then(Iterator::next) {
                    collected.ends.push((collected.lines.len(), key.clone(), end));
                }
            }
            collected.ends.push((collected.lines.len(), key.clone(), next));
            let end = std::fs::metadata(&building.path).map_or(0, |m| m.len());
            if building.finished && next >= end {
                collected.done.push(key.clone());
            }
            collected.reached.insert(key.clone(), next);
        }
        collected
    }

    /// Forgets builds whose logs have all been sent. A run's log goes with it: its lines are the project's now,
    /// and nothing on the server reads them again (a build's stays beside its build).
    pub(crate) fn forget(&self, done: &[String]) {
        let mut building = self.lock();
        for key in done {
            if let Some(gone) = building.remove(key).filter(|gone| gone.process != BUILD_PROCESS) {
                let _ = std::fs::remove_file(&gone.path);
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Building>> {
        self.building.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    fn texts(lines: &[AgentLogLine]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn sends_a_builds_log_as_it_grows_redacted_until_all_of_it_has_gone() {
        let data = TempDir::new("agent-build-logs");
        let logs = BuildLogs::default();
        let env = BTreeMap::from([("DATABASE_URL".to_owned(), "postgres://admin:hunter2@db".to_owned())]);
        let path = logs.start(data.path(), "prj_1", "rev_1", &env).unwrap();
        let shown = format!("{logs:?}");
        assert!(shown.contains("DATABASE_URL") && !shown.contains("hunter2"), "{shown}");
        std::fs::write(&path, "$ npm ci\nusing postgres://admin:hunter2@db\nhalf a li").unwrap();
        let first = logs.collect(&BTreeMap::new(), 7);
        assert_eq!(texts(&first.lines), ["$ npm ci", "using [redacted]"]);
        assert_eq!(
            (first.lines[0].process.as_str(), first.lines[0].revision.as_str(), first.lines[0].at),
            ("build", "rev_1", 7)
        );
        assert!(first.done.is_empty(), "the build is still running");
        std::fs::write(&path, "$ npm ci\nusing postgres://admin:hunter2@db\nhalf a line\nbuilt\n").unwrap();
        logs.finish("prj_1", "rev_1");
        let second = logs.collect(&first.reached, 8);
        assert_eq!(texts(&second.lines), ["half a line", "built"]);
        assert_eq!(second.done, [key("prj_1", "rev_1")]);
        logs.forget(&second.done);
        assert!(logs.collect(&second.reached, 9).reached.is_empty(), "forgotten once all of it was sent");
    }

    /// A key a build prints is on the control plane a line at a time, so each line is taken out by itself.
    #[test]
    fn sends_no_line_of_a_private_key_a_build_prints() {
        let data = TempDir::new("agent-build-logs-key");
        let logs = BuildLogs::default();
        let key = "-----BEGIN SECRET KEY-----\nMIIEvQIBADANBgkqhkiG9w0\nBAQEFAASCBKcwggSjAgEA\n-----END SECRET KEY-----\n";
        let env = BTreeMap::from([("GITHUB_APP_KEY".to_owned(), key.to_owned())]);
        let path = logs.start(data.path(), "prj_1", "rev_1", &env).unwrap();
        std::fs::write(&path, format!("$ node print.js\n{key}done\n")).unwrap();
        let sent = logs.collect(&BTreeMap::new(), 7);
        assert_eq!(
            texts(&sent.lines),
            [
                "$ node print.js",
                "-----BEGIN SECRET KEY-----",
                "[redacted]",
                "[redacted]",
                "-----END SECRET KEY-----",
                "done"
            ]
        );
    }

    #[test]
    fn keeps_a_finished_builds_log_until_the_rest_of_it_is_read() {
        let data = TempDir::new("agent-build-logs-rest");
        let logs = BuildLogs::default();
        let path = logs.start(data.path(), "prj_1", "rev_1", &BTreeMap::new()).unwrap();
        std::fs::write(&path, "one\ntwo\n").unwrap();
        logs.finish("prj_1", "rev_1");
        let sent_some = BTreeMap::from([(key("prj_1", "rev_1"), 0)]);
        let collected = logs.collect(&sent_some, 1);
        assert_eq!(collected.done.len(), 1, "read to its end this time");
        // Not sent after all (the control plane was away): read again from where it was, and kept until then.
        let again = logs.collect(&sent_some, 2);
        assert_eq!(texts(&again.lines), ["one", "two"]);
    }

    #[test]
    fn starts_a_build_run_again_with_an_empty_log() {
        let data = TempDir::new("agent-build-logs-again");
        let logs = BuildLogs::default();
        let path = logs.start(data.path(), "prj_1", "rev_1", &BTreeMap::new()).unwrap();
        std::fs::write(&path, "first run\n").unwrap();
        logs.start(data.path(), "prj_1", "rev_1", &BTreeMap::new()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    }
}
