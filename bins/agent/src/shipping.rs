//! Sending what each process printed to the control plane, line by line, with the revision's variables' values
//! redacted, and how far each process's output reached; builds' logs with them (`build_logs`), and the minutes of
//! the access log the router left beside the agent; and, once the control plane takes them, each project's whole log
//! on this server (`whole_log`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use weft_application::{redact, secrets};
use weft_contracts::{ACCESS_LOG_DIR, ACCESS_PROCESS, AgentLogLine};
use weft_ports::ProcessStatus;

use super::{Apps, split_id};

/// New log lines, and how far each process's output they reach once they are sent.
pub(crate) struct Collected {
    pub(crate) lines: Vec<AgentLogLine>,
    reached: BTreeMap<String, u64>,
    /// How many of the agent's own notes are among the lines.
    notes: usize,
    /// The builds whose logs will all have been sent once these lines are.
    builds_done: Vec<String>,
    /// The router's minutes of the access log among the lines, removed once they are sent.
    access: Vec<PathBuf>,
}

/// How far each process's output has been sent to the control plane.
#[derive(Default)]
pub(crate) struct Sent {
    pub(super) reached: BTreeMap<String, u64>,
    /// The processes started since lines were last collected, whose output began afresh: how far those lines reach is
    /// no place in it.
    begun: BTreeSet<String>,
}

impl Sent {
    /// What the agent before this one had sent.
    pub(super) fn up_to(reached: BTreeMap<String, u64>) -> Self {
        Self { reached, begun: BTreeSet::new() }
    }

    /// Process `id` was started, and prints from the beginning.
    pub(super) fn begins(&mut self, id: &str) {
        self.reached.remove(id);
        self.begun.insert(id.to_owned());
    }
}

/// The most minutes of the access log sent in one batch: a day of them waiting goes out in a few minutes.
const ACCESS_MINUTES_A_TURN: usize = 10;

/// The oldest minutes of the access log the router left beside the agent (decision 0059), as lines of the
/// process `access` whatever a file says, and the files they came from. A file that is not a minute's lines is
/// sent as nothing and removed with the rest.
fn access_minutes(data_dir: &Path) -> (Vec<AgentLogLine>, Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(data_dir.join(ACCESS_LOG_DIR)) else {
        return (Vec::new(), Vec::new());
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(".");
            name.ends_with(".json") && !name.starts_with('.')
        })
        .collect();
    // Oldest first: each is named for the minute it holds.
    files.sort_by_key(|path| {
        let minute = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<u64>().ok());
        (minute.unwrap_or(u64::MAX), path.clone())
    });
    files.truncate(ACCESS_MINUTES_A_TURN);
    let mut lines = Vec::new();
    for file in &files {
        match std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Vec<AgentLogLine>>(&b).ok()) {
            Some(minute) => lines.extend(
                minute.into_iter().map(|line| AgentLogLine { process: ACCESS_PROCESS.to_owned(), ..line }),
            ),
            None => eprintln!("{} is not a minute of the access log: it is removed unsent", file.display()),
        }
    }
    (lines, files)
}

impl Apps {
    /// Whether a process that ended said something the control plane has not taken yet, which is lost once it is
    /// started again.
    pub(crate) fn last_words_wait(&self) -> bool {
        let ended = self.runtime.processes().into_iter();
        let ended = ended.filter(|(_, status)| matches!(status, ProcessStatus::Exited { .. }));
        let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner).reached.clone();
        ended
            .map(|(id, _)| self.runtime.read_output(&id, sent.get(&id).copied().unwrap_or(0)))
            .any(|(text, _)| !text.is_empty())
    }

    /// What every process printed since it was last sent, line by line, with the revision's variables'
    /// values redacted, as the agent's own notes are. A line still being written waits for the next turn.
    pub(crate) fn collect_logs(&self, now_ms: u64) -> Collected {
        let sent = {
            let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
            sent.begun.clear();
            sent.reached.clone()
        };
        let mut notes = self.notes.lock().unwrap_or_else(PoisonError::into_inner).clone();
        for note in &mut notes {
            let env = self.env(&note.project, &note.revision);
            note.text = redact(&note.text, secrets(&env));
        }
        // A frozen app's process is not listed below, and goes on with the same output once it wakes from its snapshot:
        // what was sent of that is remembered while it sleeps.
        let frozen =
            |id: &str| split_id(id).is_some_and(|(project, revision, _)| self.is_frozen(project, revision));
        let reached = sent.iter().filter(|(id, _)| frozen(id)).map(|(id, at)| (id.clone(), *at)).collect();
        let mut collected = Collected {
            notes: notes.len(),
            lines: notes,
            reached,
            builds_done: Vec::new(),
            access: Vec::new(),
        };
        for (id, _) in self.runtime.processes() {
            let Some((project, revision, process)) = split_id(&id) else { continue };
            let (text, next) = self.runtime.read_output(&id, sent.get(&id).copied().unwrap_or(0));
            let env = self.env(project, revision);
            collected.lines.extend(super::build_logs::lines(
                &text,
                (project, revision, process),
                &env,
                now_ms,
            ));
            collected.reached.insert(id, next);
        }
        let builds = self.build_logs.collect(&sent, now_ms);
        collected.lines.extend(builds.lines);
        collected.reached.extend(builds.reached);
        collected.builds_done = builds.done;
        let (access, files) = access_minutes(&self.data_dir);
        collected.lines.extend(access);
        collected.access = files;
        collected
    }

    /// Records that collected lines reached the control plane; forgets processes that are gone.
    pub(crate) fn sent(&self, collected: Collected) {
        // The control plane took them: they join each project's whole log on this server (decision 0085).
        if let Err(error) = super::whole_log::keep(&self.data_dir, &collected.lines, self.now()) {
            eprintln!("a project's whole log on this server lacks lines the control plane took: {error}");
        }
        {
            let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
            sent.reached = collected.reached;
            let Sent { reached, begun } = &mut *sent;
            reached.retain(|id, _| !begun.contains(id));
        }
        self.build_logs.forget(&collected.builds_done);
        self.remember();
        let mut notes = self.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let taken = collected.notes.min(notes.len());
        notes.drain(..taken);
        for file in &collected.access {
            if let Err(error) = std::fs::remove_file(file) {
                eprintln!("{} was sent but stays: {error}", file.display());
            }
        }
    }
}
