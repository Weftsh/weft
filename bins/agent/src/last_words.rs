//! What a process printed that is not sent yet, kept as its output goes: started again, a process begins a new output,
//! and stopped, it has none. An app that crashed was started again in the same turn that saw it, before the turn
//! sent its lines, so the one line that said why it crashed was the one its project's logs never had.
//!
//! Its lines wait among the agent's own notes, until the control plane takes them. Those sent at this very moment may
//! go twice, which is better than never: nothing here waits for a call under way to be answered.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use weft_application::{redact, secrets};
use weft_contracts::AgentLogLine;

use super::{Apps, split_id};

/// The most kept of one output, in bytes: its end, where a crash says why.
const OF_ONE: usize = 256 * 1024;

/// The most that waits of them all while the control plane takes nothing. An app that crashes again and again fills it
/// slowly, as it waits longer each time, and what came first says most.
const OF_ALL: usize = 4 * 1024 * 1024;

/// How often an output is read on, a megabyte at a time, before what is left of it is left: it may still be printing.
const READS: usize = 64;

impl Apps {
    /// Keeps what `id` printed since it was last sent, its secrets taken out, for the next lines sent.
    pub(super) fn keep_last_words(&self, id: &str) {
        let Some((project, revision, process)) = split_id(id) else { return };
        let mut next = self.sent.lock().unwrap_or_else(PoisonError::into_inner).get(id).copied().unwrap_or(0);
        let (mut kept, mut cut) = (String::new(), 0);
        for _ in 0..READS {
            let (more, reached) = self.runtime.read_output(id, next);
            if more.is_empty() {
                break;
            }
            next = reached;
            kept.push_str(&more);
            cut += keep_end(&mut kept, OF_ONE);
        }
        if kept.is_empty() && cut == 0 {
            return;
        }
        let env = self.env(project, revision);
        let at = self.now().as_millis();
        let mut notes = self.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting: usize = notes.iter().map(|note| note.text.len()).sum();
        cut += keep_end(&mut kept, OF_ALL.saturating_sub(waiting));
        let missing =
            format!("weft: {} KB before this were printed too, more than is kept", cut.div_ceil(1024));
        let lines = (cut > 0).then_some(missing.as_str()).into_iter().chain(kept.lines());
        notes.extend(lines.map(|line| AgentLogLine {
            project: project.to_owned(),
            revision: revision.to_owned(),
            process: process.to_owned(),
            at,
            text: redact(line, secrets(&env)),
        }));
        drop(notes);
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).insert(id.to_owned(), next);
    }

    /// `id` begins a new output: nothing of it is sent, and how far the one before was says nothing of it.
    pub(super) fn begins_output(&self, id: &str) {
        self.outputs.begin(id);
        self.memory.begin(id);
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    }

    /// Stops the process `id`, of which nothing stays but its last lines.
    pub(super) fn stop(&self, id: &str) {
        self.listening().remove(id);
        self.down().remove(id);
        self.retiring_now().remove(id);
        self.tell_of_memory_at_last(id, false);
        self.keep_last_words(id);
        if let Err(reason) = self.runtime.stop(id) {
            let (project, revision, process) = super::split_id(id).unwrap_or_default();
            tracing::error!(project, revision, process, %reason, "could not stop a process");
            return;
        }
        self.outputs.end(id);
        self.memory.end(id);
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    }
}

/// The outputs processes began while this agent ran, each by a number of its own: how far one was sent is never taken
/// for how far the next one was.
#[derive(Debug, Default)]
pub(super) struct Outputs {
    began: AtomicU64,
    of: Mutex<BTreeMap<String, u64>>,
}

impl Outputs {
    /// Which output each process has now; none for one an agent before this one started.
    pub(super) fn now(&self) -> BTreeMap<String, u64> {
        self.of.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn begin(&self, id: &str) {
        let output = self.began.fetch_add(1, Ordering::Relaxed);
        self.of.lock().unwrap_or_else(PoisonError::into_inner).insert(id.to_owned(), output);
    }

    fn end(&self, id: &str) {
        self.of.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    }
}

/// Cuts `text` to its end, `most` bytes at most, from the start of a line; how many bytes went.
pub(crate) fn keep_end(text: &mut String, most: usize) -> usize {
    if text.len() <= most {
        return 0;
    }
    let from = text.len() - most;
    let after = text.as_bytes().iter().skip(from.saturating_sub(1)).position(|byte| *byte == b'\n');
    let cut = after.map_or(text.len(), |at| from.saturating_sub(1) + at + 1);
    text.drain(..cut);
    cut
}

#[cfg(test)]
#[path = "last_words_tests.rs"]
mod tests;
