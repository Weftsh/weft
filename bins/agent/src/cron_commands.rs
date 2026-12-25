//! Crons that run a command (decision 0095): at its time, a cron's command runs once on the server that serves
//! production, as `weft run` runs one (`one_off`): in a throwaway copy of production's build, with the variables it
//! runs with. What it prints goes to the project's logs as the process `cron` as it prints it, and then how it ended,
//! in the same log so the end comes after its output. A cron whose last run here is still going is not started again.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use weft_application::{DueCron, redact, secrets};
use weft_ports::CommandOutcome;

use crate::one_off::{OneOff, minutes};

/// The process a cron's lines come from, a path cron's call and a command alike.
pub(crate) const CRON_PROCESS: &str = "cron";

/// The command crons running on this server, by project and command.
#[derive(Debug, Default)]
pub(crate) struct Running(Mutex<BTreeSet<(String, String)>>);

/// A command cron's place in `Running`, given up when it is dropped: when its run ends, however it ends.
#[derive(Debug)]
pub(crate) struct Place {
    running: Arc<Running>,
    key: (String, String),
}

impl Running {
    /// Its place for `command` of `project`, or `None` while its last run here is still going.
    pub(crate) fn take(self: &Arc<Self>, project: &str, command: &str) -> Option<Place> {
        let key = (project.to_owned(), command.to_owned());
        let taken = self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone());
        taken.then(|| Place { running: Arc::clone(self), key })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.running.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.key);
    }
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
        let begun = self.begin(project, revision, |logs, env| {
            logs.start_keyed(&log, key, (project, revision, CRON_PROCESS), env)
        });
        let begun = match begun {
            Ok(begun) => begun,
            Err(error) => {
                tracing::error!(project, revision, command, %error, "cannot run a cron");
                return;
            }
        };
        let started = Instant::now();
        // Under the disk floor nothing new starts (decision 0185).
        let ran = match self.floor.refusal() {
            Some(refusal) => Err(refusal),
            None => self.run_in_copy(project, revision, command, &begun, &copy, &log),
        };
        let _ = weft_folders::remove(&copy);
        let said = ended(command, ran, started.elapsed(), self.timeout);
        if let Err(error) = append(&log, &redact(&said, secrets(begun.env()))) {
            tracing::warn!(project, revision, command, %error, "cannot say how a cron ended");
        }
        self.apps.build_logs.finish_as(key);
    }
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
