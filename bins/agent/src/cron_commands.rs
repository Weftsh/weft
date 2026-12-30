//! Crons that run a command (decision 0095): at its time, a cron's command runs once on the server that serves
//! production, as `weft run` runs one (`one_off`): in a throwaway copy of production's build, with the variables it
//! runs with. What it prints goes to the project's logs as the process `cron` as it prints it, and then how it ended,
//! in the same log so the end comes after its output. A cron whose last run here is still going is not started again.
//!
//! A run outlives the agent that started it where apps are plain processes. So each is recorded in `<data>/cron-runs`
//! before it starts, and its processes carry the record's path: the next agent knows of it until the last of them ends.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use weft_application::{DueCron, redact, secrets};
use weft_ports::CommandOutcome;

use crate::kept_file::read_if_there;
use crate::one_off::{OneOff, minutes};

/// The process a cron's lines come from, a path cron's call and a command alike.
pub(crate) const CRON_PROCESS: &str = "cron";

/// Where the runs under way are recorded, and the variable that names a run's record to its processes.
const RECORDS: &str = "cron-runs";
const MARK: &str = "WEFT_CRON_RUN";

/// The command crons running on this server, by project and command.
#[derive(Debug, Default)]
pub(crate) struct Running {
    /// Those this agent started, or is about to.
    ours: Mutex<BTreeSet<(String, String)>>,
    /// Those the agent before it left, by their records: none for one whose record cannot be read yet.
    left: Mutex<BTreeMap<PathBuf, Option<(String, String)>>>,
}

/// A command cron's place in `Running`, given up when it is dropped: when its run ends, however it ends.
#[derive(Debug)]
pub(crate) struct Place {
    running: Arc<Running>,
    key: (String, String),
}

impl Running {
    /// With the runs the agent before this one recorded in `data_dir` and did not see end.
    pub(crate) fn at_start(data_dir: &Path) -> Self {
        let records = std::fs::read_dir(data_dir.join(RECORDS)).into_iter().flatten().flatten();
        let left = records.filter_map(|record| {
            let path = record.path();
            match read(&path) {
                Ok(of) => Some((path, Some(of?))),
                Err(error) => {
                    tracing::warn!(
                        path = %path.display(),
                        %error,
                        "cannot read which cron's command the agent before this one left running: it may be started a \
                         second time until this can be read"
                    );
                    Some((path, None))
                }
            }
        });
        Self { ours: Mutex::default(), left: Mutex::new(left.collect()) }
    }

    /// Whether any runs of `project`, or is about to.
    pub(crate) fn any_of(&self, project: &str) -> bool {
        self.ours.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(of, _)| of == project)
            || self.left_running().iter().any(|(of, _)| of == project)
    }

    /// Those the agent before left that still run, but for one whose record still cannot be read. The record of one that
    /// ended goes, read or not.
    fn left_running(&self) -> Vec<(String, String)> {
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        if !left.is_empty() {
            let runs = marks();
            left.retain(|record, of| {
                if !runs.contains(record) {
                    let _ = std::fs::remove_file(record);
                    return false;
                }
                if of.is_none() {
                    // Why it cannot be read was said as the agent started. One that is no record is let go, as then.
                    match read(record) {
                        Ok(Some(now)) => *of = Some(now),
                        Ok(None) => return false,
                        Err(_) => {}
                    }
                }
                true
            });
        }
        left.values().flatten().cloned().collect()
    }

    /// Its place for `command` of `project`, or `None` while its last run here is still going.
    pub(crate) fn take(self: &Arc<Self>, project: &str, command: &str) -> Option<Place> {
        let key = (project.to_owned(), command.to_owned());
        let taken = self.ours.lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone());
        // Dropped, a place is given back.
        let place = taken.then(|| Place { running: Arc::clone(self), key: key.clone() })?;
        (!self.left_running().contains(&key)).then_some(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.running.ours.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.key);
    }
}

/// The run recorded at `path`: none where there is none, or what is there is no record.
fn read(path: &Path) -> std::io::Result<Option<(String, String)>> {
    Ok(read_if_there(path)?.and_then(|held| serde_json::from_slice(&held).ok()))
}

/// The records named by the processes of this server that carry one.
fn marks() -> BTreeSet<PathBuf> {
    let processes = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let marks = processes.filter_map(|process| {
        let env = std::fs::read(process.path().join("environ")).ok()?;
        let named = env
            .split(|byte| *byte == 0)
            .find_map(|entry| entry.strip_prefix(MARK.as_bytes())?.strip_prefix(b"="))?;
        Some(PathBuf::from(OsStr::from_bytes(named)))
    });
    marks.collect()
}

/// What the logs say of a command cron not started because its last run is still going.
pub(crate) fn skipped(command: &str) -> String {
    format!("skipped `{command}`: its last run on this server is still going")
}

impl OneOff {
    /// Runs a cron's command once, known by `key` (unique to it on this server) while its log is sent.
    pub(crate) fn run_cron(&self, due: &DueCron, command: &str, key: &str) {
        let (project, revision) = (due.project.as_str(), due.revision.as_str());
        let runs = self.data_dir.join("runs");
        let (copy, log) = (runs.join(key), runs.join(format!("{key}.log")));
        let record = self.data_dir.join(RECORDS).join(key);
        let begun = self.begin(project, revision, |logs, env| {
            logs.start_keyed(&log, key, (project, revision, CRON_PROCESS), env)
        });
        let begun = match begun {
            Ok(begun) => begun.marked(MARK, record.to_string_lossy().into_owned()),
            Err(error) => {
                tracing::error!(project, revision, command, %error, "cannot run a cron");
                return;
            }
        };
        let started = Instant::now();
        // Under the disk floor nothing new starts (decision 0185).
        let ran = match self.floor.refusal() {
            Some(refusal) => Err(refusal),
            None => recorded(&record, project, command)
                .and_then(|()| self.run_in_copy(project, revision, command, &begun, &copy, &log)),
        };
        let _ = std::fs::remove_file(&record);
        let _ = weft_folders::remove(&copy);
        let said = ended(command, ran, started.elapsed(), self.timeout);
        if let Err(error) = append(&log, &redact(&said, secrets(begun.env()))) {
            tracing::warn!(project, revision, command, %error, "cannot say how a cron ended");
        }
        self.apps.build_logs.finish_as(key);
    }
}

/// Records a run at `record` before it starts.
fn recorded(record: &Path, project: &str, command: &str) -> Result<(), String> {
    record
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(record, serde_json::to_vec(&(project, command))?))
        .map_err(|e| format!("cannot record that it runs: {e}"))
}

/// How a cron's command ended, in a line for the project's logs.
fn ended(command: &str, ran: Result<CommandOutcome, String>, took: Duration, limit: Duration) -> String {
    match ran {
        Ok(ended) if ended.timed_out => format!("ran out of time after {} and was stopped", minutes(limit)),
        Ok(CommandOutcome { exit_code: Some(code), .. }) => {
            format!("exited with code {code} after {}", short(took))
        }
        Ok(_) => "was stopped before it ended".to_owned(),
        Err(why) => format!("could not run `{command}`: {why}"),
    }
}

/// A short time, as a person reads it: `41 ms`, `3 s`.
fn short(took: Duration) -> String {
    match took.as_millis() {
        ms @ 0..1_000 => format!("{ms} ms"),
        _ => format!("{} s", took.as_secs()),
    }
}

fn append(log: &Path, line: &str) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(log)?;
    file.write_all(format!("{line}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(exit_code: Option<i32>, timed_out: bool) -> Result<CommandOutcome, String> {
        Ok(CommandOutcome {
            succeeded: exit_code == Some(0),
            exit_code,
            timed_out,
            output_tail: String::new(),
        })
    }

    #[test]
    fn says_how_a_cron_command_ended() {
        let limit = Duration::from_secs(900);
        let said = |ran, took| ended("node digest.js", ran, Duration::from_millis(took), limit);
        assert_eq!(said(outcome(Some(0), false), 2_400), "exited with code 0 after 2 s");
        assert_eq!(said(outcome(Some(3), false), 41), "exited with code 3 after 41 ms");
        assert_eq!(said(outcome(None, true), 900_000), "ran out of time after 15 minutes and was stopped");
        assert_eq!(said(outcome(None, false), 10), "was stopped before it ended");
        assert_eq!(
            said(Err("this server no longer has the build of rev_1".to_owned()), 0),
            "could not run `node digest.js`: this server no longer has the build of rev_1"
        );
    }

    #[test]
    fn a_command_cron_never_runs_twice_at_once_and_its_place_comes_back_when_its_run_ends() {
        let running = Arc::new(Running::default());
        let place = running.take("prj_1", "node digest.js").expect("nothing runs yet");
        assert!(running.take("prj_1", "node digest.js").is_none(), "its last run is still going");
        let other = running.take("prj_1", "node other.js").expect("another command runs beside it");
        assert!(running.take("prj_2", "node digest.js").is_some(), "and another project's");
        drop(place);
        assert!(running.take("prj_1", "node digest.js").is_some(), "its run ended");
        drop(other);
    }

    /// Its log cannot be made, as a file stands where its folder goes.
    #[test]
    fn a_cron_that_cannot_run_is_an_error_with_its_command_in_a_field() {
        let data = weft_testkit::TempDir::new("agent-cron-cannot-run");
        std::fs::write(data.path().join("runs"), "").unwrap();
        let runtime = Arc::<weft_adapter_fakes::MemoryRuntime>::default();
        let runner = weft_adapter_fakes::ScriptedRunner::default();
        let agent = crate::claimed::tests::agent_of(&data, "http://127.0.0.1:1", runner, runtime);
        let command = "node digest.js --for acme";
        let due = DueCron {
            project: "prj_1".to_owned(),
            revision: "rev_1".to_owned(),
            host: "shop.weft.localhost".to_owned(),
            task: weft_domain::CronTask::Command(command.to_owned()),
        };
        let one_off = agent.one_off();
        let ((), events) = weft_testkit::traced(|| one_off.run_cron(&due, command, "cron-1"));
        let [said] = events.as_slice() else { panic!("one line: {events:?}") };
        assert_eq!((said.level.as_str(), said.message()), ("ERROR", "cannot run a cron"));
        for (field, value) in [("project", "prj_1"), ("revision", "rev_1"), ("command", command)] {
            assert_eq!(said.fields.get(field).map(String::as_str), Some(value), "{field} of {said:?}");
        }
        let error = said.fields.get("error").map_or("", String::as_str);
        assert!(error.starts_with("cannot start the log at "), "{said:?}");
        assert!(!error.contains(command), "{said:?}");
    }
}
