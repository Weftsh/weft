//! The services of `MemoryRuntime`: it runs them as it runs apps, and tests say how the commands run in them end.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use weft_ports::{CommandOutcome, ProcessSpec, ProcessStatus, RuntimeError};

use crate::{MemoryRuntime, lock};

/// How a command in a service ended, or why none was run.
pub(crate) type Ended = Result<CommandOutcome, RuntimeError>;

/// What a test does each time a process was started.
pub(crate) struct AsStarted(pub(crate) Box<dyn Fn(&str) + Send + Sync>);

impl std::fmt::Debug for AsStarted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AsStarted")
    }
}

type AsStopped = Arc<dyn Fn(&str) + Send + Sync>;
type Ends = Arc<dyn Fn(&str, &[String]) -> CommandOutcome + Send + Sync>;

#[derive(Default)]
pub(crate) struct Services {
    /// Why it cannot run services, when a test says it cannot.
    unable: Mutex<Option<String>>,
    /// How each command ends, where a test says: until then each succeeds and prints nothing.
    ends: Mutex<Option<Ends>>,
    /// Each command run so far, with its limit.
    ran: Mutex<Vec<(Vec<String>, Duration)>>,
    /// Why it cannot stop anything, when a test says it cannot.
    unstopped: Mutex<Option<String>>,
    /// What a test does each time a process was stopped.
    as_stopped: Mutex<Option<AsStopped>>,
    /// The process whose output it cannot size, when a test says so.
    unsized_output: Mutex<Option<String>>,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services").field("unable", &self.unable).finish_non_exhaustive()
    }
}

impl MemoryRuntime {
    /// Makes it a runtime that runs no service, for `why`, as one over plain processes.
    pub fn cannot_run_services(&self, why: &str) {
        *lock(&self.services.unable) = Some(why.to_owned());
    }

    /// Makes it one that runs services again, as after an update of the runtime service.
    pub fn can_run_services(&self) {
        *lock(&self.services.unable) = None;
    }

    /// Has each command run in a service from now on end as `ends` says of the service's id and the command's words,
    /// which may do what the command would have done, as write a dump.
    pub fn commands_end(&self, ends: impl Fn(&str, &[String]) -> CommandOutcome + Send + Sync + 'static) {
        *lock(&self.services.ends) = Some(Arc::new(ends));
    }

    /// Makes every stop fail, for `why`, until a test says `None`: what runs runs on.
    pub fn cannot_stop(&self, why: Option<&str>) {
        *lock(&self.services.unstopped) = why.map(str::to_owned);
    }

    /// Makes it one that cannot tell how large the output of `id` is, until a test says `None`.
    pub fn cannot_size_output(&self, id: Option<&str>) {
        *lock(&self.services.unsized_output) = id.map(str::to_owned);
    }

    /// Does `this` with a process's id each time one was stopped, or was not there to stop, before whoever stopped it
    /// goes on: as a start that waited for the stop.
    pub fn as_stopped(&self, this: impl Fn(&str) + Send + Sync + 'static) {
        *lock(&self.services.as_stopped) = Some(Arc::new(this));
    }

    /// The words of each command run in a service so far, and how long it might take, in turn.
    pub fn commands_run(&self) -> Vec<(Vec<String>, Duration)> {
        lock(&self.services.ran).clone()
    }
}

impl Services {
    pub(crate) fn run(&self) -> Result<(), String> {
        lock(&self.unable).clone().map_or(Ok(()), Err)
    }

    pub(crate) fn may_stop(&self, id: &str) -> Result<(), RuntimeError> {
        let why = lock(&self.unstopped).clone();
        why.map_or(Ok(()), |reason| Err(RuntimeError::Stop { id: id.to_owned(), reason }))
    }

    pub(crate) fn sizes_output(&self, id: &str) -> bool {
        lock(&self.unsized_output).as_deref() != Some(id)
    }

    pub(crate) fn stopped(&self, id: &str) {
        let this = lock(&self.as_stopped).clone();
        if let Some(this) = this {
            this(id);
        }
    }

    /// Whether it starts `spec`: a service only where it runs services.
    pub(crate) fn take(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        if spec.service.is_none() {
            return Ok(());
        }
        self.run().map_err(|reason| RuntimeError::Start { id: spec.id.clone(), reason })
    }

    /// How `words` end in `id`, which is `process` where the runtime knows it.
    pub(crate) fn run_in(
        &self,
        id: &str,
        process: Option<&(ProcessSpec, ProcessStatus)>,
        words: &[String],
        limit: Duration,
    ) -> Ended {
        let refused = |reason: String| RuntimeError::RunIn { id: id.to_owned(), reason };
        self.run().map_err(refused)?;
        if !matches!(process, Some((ProcessSpec { service: Some(_), .. }, ProcessStatus::Running))) {
            return Err(refused("no service runs under this id".to_owned()));
        }
        lock(&self.ran).push((words.to_vec(), limit));
        // Let go of first: what a test does as a command ends may be to say how the next one does.
        let ends = lock(&self.ends).clone();
        let quietly = CommandOutcome {
            succeeded: true,
            exit_code: Some(0),
            timed_out: false,
            output_tail: String::new(),
        };
        Ok(ends.map_or(quietly, |ends| ends(id, words)))
    }
}

#[cfg(test)]
mod tests {
    use weft_ports::Runtime;
    use weft_testkit::TempDir;
    use weft_testkit::runtime::{ends_with, goes_on, long_running, service};

    use super::*;

    fn ended(exit_code: Option<i32>, output_tail: &str) -> CommandOutcome {
        CommandOutcome {
            succeeded: exit_code == Some(0),
            exit_code,
            timed_out: exit_code.is_none(),
            output_tail: output_tail.to_owned(),
        }
    }

    /// One whose commands end as the contract's would in a container.
    fn told() -> (MemoryRuntime, TempDir) {
        let runtime = MemoryRuntime::default();
        runtime.commands_end(|_, words| {
            let code =
                if words == goes_on() { None } else { Some(if words == ends_with(3) { 3 } else { 0 }) };
            ended(code, "dumping\n")
        });
        (runtime, TempDir::new("memory-runtime"))
    }

    weft_testkit::runtime_services_contract!(told(), service = |dir: &TempDir| service("svc_1", dir.path()));

    /// Where a test says it runs no services, it is still a runtime.
    mod unable {
        use super::*;

        fn unable() -> MemoryRuntime {
            let runtime = MemoryRuntime::default();
            runtime.cannot_run_services("its runtime is not root");
            runtime
        }

        weft_testkit::runtime_contract!((unable(), ()));
    }

    #[test]
    fn a_command_succeeds_until_a_test_says_how_it_ends() {
        let (runtime, dir) = (MemoryRuntime::default(), TempDir::new("memory-runtime"));
        runtime.start(&service("svc_1", dir.path())).unwrap();
        let words = ["pg_dump".to_owned()];
        let run = || runtime.run_in("svc_1", &words, Duration::from_secs(1)).unwrap();
        assert_eq!(run(), ended(Some(0), ""));
        assert_eq!(runtime.commands_run(), [(words.to_vec(), Duration::from_secs(1))]);
        runtime.commands_end(|id, words| ended(Some(1), &format!("{id}: {words:?} failed")));
        assert_eq!(run(), ended(Some(1), "svc_1: [\"pg_dump\"] failed"));
    }

    #[test]
    fn sizes_every_output_but_the_one_a_test_says_it_cannot() {
        let (runtime, dir) = (MemoryRuntime::default(), TempDir::new("memory-runtime"));
        for id in ["svc_1", "svc_2"] {
            runtime.start(&service(id, dir.path())).unwrap();
        }
        let sized = || ["svc_1", "svc_2"].map(|id| runtime.output_bytes(id));
        runtime.cannot_size_output(Some("svc_1"));
        assert_eq!(sized(), [None, Some(0)]);
        runtime.cannot_size_output(None);
        assert_eq!(sized(), [Some(0), Some(0)]);
    }

    #[test]
    fn runs_no_command_in_a_service_that_ended() {
        let (runtime, dir) = told();
        runtime.start(&service("svc_1", dir.path())).unwrap();
        runtime.exit("svc_1", Some(1), "out of disk");
        let refused = runtime.run_in("svc_1", &ends_with(0), Duration::from_secs(1)).unwrap_err();
        assert_eq!(refused.to_string(), "could not run a command in `svc_1`: no service runs under this id");
    }

    #[test]
    fn runs_apps_and_no_service_where_a_test_says_it_cannot() {
        let (runtime, dir) = told();
        runtime.cannot_run_services("its runtime is not root");
        assert_eq!(runtime.runs_services(), Err("its runtime is not root".to_owned()));
        let refused = runtime.start(&service("svc_1", dir.path())).unwrap_err().to_string();
        assert_eq!(refused, "could not start `svc_1`: its runtime is not root");
        let refused = runtime.run_in("svc_1", &ends_with(0), Duration::from_secs(1)).unwrap_err().to_string();
        assert_eq!(refused, "could not run a command in `svc_1`: its runtime is not root");
        runtime.start(&long_running("prj_1.rev_1.web", &dir)).unwrap();
        assert_eq!(runtime.processes().unwrap().len(), 1, "the app, and no service");
    }
}
