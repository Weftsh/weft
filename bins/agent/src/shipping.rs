//! Sending what each process printed to the control plane, line by line, with the revision's variables' values
//! redacted, and how far each process's output reached; builds' logs with them (`build_logs`).

use std::collections::BTreeMap;
use std::sync::PoisonError;

use weft_application::redact;
use weft_contracts::AgentLogLine;

use super::{Apps, split_id};

/// New log lines, and how far each process's output they reach once they are sent.
pub(crate) struct Collected {
    pub(crate) lines: Vec<AgentLogLine>,
    reached: BTreeMap<String, u64>,
    /// How many of the agent's own notes are among the lines.
    notes: usize,
    /// The builds whose logs will all have been sent once these lines are.
    builds_done: Vec<String>,
}

impl Apps {
    /// What every process printed since it was last sent, line by line, with the revision's variables'
    /// values redacted, as the agent's own notes are. A line still being written waits for the next turn.
    pub(crate) fn collect_logs(&self, now_ms: u64) -> Collected {
        let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut notes = self.notes.lock().unwrap_or_else(PoisonError::into_inner).clone();
        for note in &mut notes {
            let env = self.env(&note.project, &note.revision);
            note.text = redact(&note.text, env.values().map(String::as_str));
        }
        let mut collected =
            Collected { notes: notes.len(), lines: notes, reached: BTreeMap::new(), builds_done: Vec::new() };
        for (id, _) in self.runtime.processes() {
            let Some((project, revision, process)) = split_id(&id) else { continue };
            let (text, next) = self.runtime.read_output(&id, sent.get(&id).copied().unwrap_or(0));
            let env = self.env(project, revision);
            for line in text.lines() {
                collected.lines.push(AgentLogLine {
                    project: project.to_owned(),
                    revision: revision.to_owned(),
                    process: process.to_owned(),
                    at: now_ms,
                    text: redact(line, env.values().map(String::as_str)),
                });
            }
            collected.reached.insert(id, next);
        }
        let builds = self.build_logs.collect(&sent, now_ms);
        collected.lines.extend(builds.lines);
        collected.reached.extend(builds.reached);
        collected.builds_done = builds.done;
        collected
    }

    /// Records that collected lines reached the control plane; forgets processes that are gone.
    pub(crate) fn sent(&self, collected: Collected) {
        *self.sent.lock().unwrap_or_else(PoisonError::into_inner) = collected.reached;
        self.build_logs.forget(&collected.builds_done);
        self.remember();
        let mut notes = self.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let taken = collected.notes.min(notes.len());
        notes.drain(..taken);
    }
}
