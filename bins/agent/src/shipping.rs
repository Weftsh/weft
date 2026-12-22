//! Sending what each process printed to the control plane, line by line, with the revision's variables' values
//! redacted, and how far each process's output reached; builds' logs with them (`build_logs`), and the minutes of
//! the access log the router left beside the agent; and, once the control plane takes them, each project's whole log
//! on this server (`whole_log`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use weft_application::{redact, secrets};
use weft_contracts::{ACCESS_LOG_DIR, ACCESS_PROCESS, AgentLogLine, ErrorCode, MOST_AT_ONCE, SentLine};

use super::build_logs::{line_ends, lines};
use super::{Apps, split_id};

/// The most bytes of lines one call carries, as the wire writes them: half of what the control plane reads of a call,
/// so a thousand long lines are sent in several and never refused for their size.
const MOST_BYTES: usize = 1024 * 1024;

/// What the agent's own note about lines it stopped sending starts with, so one refused in turn makes no other.
const REFUSED: &str = "weft: the control plane does not take";

/// New log lines, and what is remembered as they are taken.
#[derive(Default)]
pub(crate) struct Collected {
    pub(crate) lines: Vec<AgentLogLine>,
    /// Each with how many of the lines, from the first, must have been taken for it, in that order: those not
    /// remembered yet.
    marks: VecDeque<(usize, Mark)>,
    /// How many of the lines have been taken.
    taken: usize,
    /// Which output each process had as these were read, of those it began while this agent ran.
    begun: BTreeMap<String, u64>,
    /// Outputs that go on though nothing was read of them: how far each was sent is not forgotten.
    going_on: BTreeSet<String>,
}

/// What is remembered once lines have been taken, so none is sent twice and none is lost.
enum Mark {
    /// One of the agent's own notes went.
    Note,
    /// A process's output, or a build's log, was sent up to this byte.
    Reached(String, u64),
    /// All of a build's log went.
    BuildDone(String),
    /// All of a minute of the router's access log went.
    Access(PathBuf),
}

/// What there is to remember of lines that were taken.
#[derive(Default)]
struct Reached {
    notes: usize,
    reached: BTreeMap<String, u64>,
    builds: Vec<String>,
}

impl Collected {
    /// What the first `count` of the lines, taken now, are remembered by, but of a process that began another output
    /// than these were read of, by `now`: that one's first lines would be passed over. The access log's minutes among
    /// them go.
    fn reached(&mut self, count: usize, now: &BTreeMap<String, u64>) -> Reached {
        self.taken = count.max(self.taken);
        let mut found = Reached::default();
        while let Some((_, mark)) = self.marks.pop_front_if(|(after, _)| *after <= count) {
            match mark {
                Mark::Note => found.notes += 1,
                Mark::Reached(key, _) if now.get(&key) != self.begun.get(&key) => {}
                Mark::Reached(key, at) => {
                    found.reached.insert(key, at);
                }
                Mark::BuildDone(key) => found.builds.push(key),
                Mark::Access(file) => {
                    if let Err(error) = std::fs::remove_file(&file) {
                        tracing::warn!("{} was sent but stays: {error}", file.display());
                    }
                }
            }
        }
        found
    }

    /// Remembers `mark` once every line collected so far has been taken.
    fn mark(&mut self, mark: Mark) {
        self.marks.push_back((self.lines.len(), mark));
    }

    /// The lines in batches one call each carries: at most a thousand of them, and `MOST_BYTES`.
    fn batches(&self) -> Vec<Range<usize>> {
        let mut batches = Vec::new();
        let (mut start, mut bytes) = (0, 0);
        for (index, line) in self.lines.iter().enumerate() {
            let size = serde_json::to_vec(&SentLine::from(line)).map_or(0, |line| line.len() + 1);
            if index > start && (index - start == MOST_AT_ONCE || bytes + size > MOST_BYTES) {
                batches.push(start..index);
                (start, bytes) = (index, 0);
            }
            bytes += size;
        }
        if start < self.lines.len() {
            batches.push(start..self.lines.len());
        }
        batches
    }
}

/// The most minutes of the access log sent in one batch: a day of them waiting goes out in a few minutes.
const ACCESS_MINUTES_A_TURN: usize = 10;

/// The oldest minutes of the access log the router left beside the agent (decision 0059): each file with its lines, of
/// the process `access` whatever it says. A file that is not a minute's lines is sent as nothing and removed with the
/// rest.
fn access_minutes(data_dir: &Path) -> Vec<(PathBuf, Vec<AgentLogLine>)> {
    let Ok(entries) = std::fs::read_dir(data_dir.join(ACCESS_LOG_DIR)) else { return Vec::new() };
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
    let lines = |file: &Path| {
        let read = std::fs::read(file).ok();
        let Some(minute) = read.and_then(|b| serde_json::from_slice::<Vec<AgentLogLine>>(&b).ok()) else {
            tracing::warn!("{} is not a minute of the access log: it is removed unsent", file.display());
            return Vec::new();
        };
        minute.into_iter().map(|line| AgentLogLine { process: ACCESS_PROCESS.to_owned(), ..line }).collect()
    };
    files
        .into_iter()
        .map(|file| {
            let read = lines(&file);
            (file, read)
        })
        .collect()
}

impl Apps {
    /// What every process printed since it was last sent, line by line, with the revision's variables'
    /// values redacted, as the agent's own notes are. A line still being written waits for the next turn.
    pub(crate) fn collect_logs(&self, now_ms: u64) -> Collected {
        let mut collected = Collected { begun: self.outputs.now(), ..Collected::default() };
        let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let notes = self.notes.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut envs = BTreeMap::new();
        for mut note in notes {
            let of = (note.project.clone(), note.revision.clone());
            let env = envs.entry(of).or_insert_with(|| self.env(&note.project, &note.revision));
            note.text = redact(&note.text, secrets(env));
            collected.lines.push(note);
            collected.mark(Mark::Note);
        }
        // Not told what runs, it sends none of what the apps printed, and forgets of none how far it was sent. A frozen
        // app's outputs go on where they were once it is woken, and none of them is listed until then.
        let listed = self.listed();
        let frozen = |id: &str| split_id(id).is_some_and(|(p, r, _)| self.is_frozen(p, r));
        collected.going_on = sent.keys().filter(|id| listed.is_none() || frozen(id)).cloned().collect();
        for (id, _) in listed.into_iter().flatten() {
            let Some((project, revision, process)) = split_id(&id) else { continue };
            let from = sent.get(&id).copied().unwrap_or(0);
            let read = self.runtime.read_output(&id, from);
            let env = self.env(project, revision);
            collected.output(&id, (project, revision, process), &env, (from, read), now_ms);
        }
        let (builds, before) = (self.build_logs.collect(&sent, now_ms), collected.lines.len());
        collected.lines.extend(builds.lines);
        let ends = builds.ends.into_iter().map(|(count, key, end)| (before + count, Mark::Reached(key, end)));
        collected.marks.extend(ends);
        for build in builds.done {
            collected.mark(Mark::BuildDone(build));
        }
        for (file, lines) in access_minutes(&self.data_dir) {
            collected.lines.extend(lines);
            collected.mark(Mark::Access(file));
        }
        collected
    }

    /// Remembers that the first `count` of the lines collected have been taken: those not yet remembered join each
    /// project's whole log on this server (decision 0085), and none of them is sent again.
    pub(crate) fn taken(&self, collected: &mut Collected, count: usize) {
        let lines = collected.lines.get(collected.taken..count).unwrap_or_default();
        if let Err(error) = super::whole_log::keep(&self.data_dir, lines, self.now()) {
            tracing::warn!(
                "a project's whole log on this server lacks lines the control plane took: {error}"
            );
        }
        let Reached { notes, reached, builds } = collected.reached(count, &self.outputs.now());
        if !reached.is_empty() || !builds.is_empty() {
            self.sent.lock().unwrap_or_else(PoisonError::into_inner).extend(reached);
            self.build_logs.forget(&builds);
            self.remember();
        }
        let mut waiting = self.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let taken = notes.min(waiting.len());
        waiting.drain(..taken);
    }

    /// Forgets how far the output of processes and builds that are gone was sent, but of one begun since.
    pub(crate) fn forget_gone(&self, collected: &Collected) {
        let reached = |mark: &(usize, Mark)| match &mark.1 {
            Mark::Reached(key, _) => Some(key.clone()),
            Mark::Note | Mark::BuildDone(_) | Mark::Access(_) => None,
        };
        let mut here: BTreeSet<String> = collected.marks.iter().filter_map(reached).collect();
        here.extend(collected.going_on.iter().cloned());
        let now = self.outputs.now();
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sent.retain(|key, _| here.contains(key) || now.get(key) != collected.begun.get(key));
    }

    /// Says in the logs of the projects `lines` are of that the control plane does not take them.
    fn say_refused(&self, lines: &[AgentLogLine], why: &str) {
        let mut refused: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for line in lines.iter().filter(|line| !line.text.starts_with(REFUSED)) {
            *refused.entry((&line.project, &line.revision)).or_default() += 1;
        }
        for ((project, revision), count) in refused {
            let said = format!(
                "{REFUSED} some lines printed here ({count} of them: {why}); this server's whole log has them"
            );
            tracing::warn!("{project}/{revision}: {said}");
            self.note(project, revision, "weft", said);
        }
    }
}

impl Collected {
    /// Adds what `(text, next)`, read of `key`'s output from byte `from`, holds: lines `of` a project's revision's process,
    /// redacted with `env`'s values.
    pub(crate) fn output(
        &mut self,
        key: &str,
        of: (&str, &str, &str),
        env: &BTreeMap<String, String>,
        (from, (text, next)): (u64, (String, u64)),
        at: u64,
    ) {
        let mut ends = line_ends(&text, from, next);
        for line in lines(&text, of, env, at) {
            self.lines.push(line);
            if let Some(end) = ends.as_mut().and_then(Iterator::next) {
                self.mark(Mark::Reached(key.to_owned(), end));
            }
        }
        self.mark(Mark::Reached(key.to_owned(), next));
    }
}

impl crate::Agent {
    /// Sends what the apps printed since the last turn, a batch at a time, each remembered as it is taken: what an
    /// outage keeps from going is sent next turn, and nothing before it twice. A batch the control plane refuses as
    /// invalid would be refused every time and hold back all that follows it, so it is passed over, and the project's
    /// log says so.
    pub(crate) fn ship_logs(&self) {
        let _shipping = self.shipping.lock().unwrap_or_else(PoisonError::into_inner);
        let mut collected = self.apps.collect_logs(self.apps.now().as_millis());
        self.apps.forget_gone(&collected);
        self.apps.taken(&mut collected, 0);
        for batch in collected.batches() {
            let lines = collected.lines.get(batch.clone()).unwrap_or_default();
            match self.client.logs(lines.iter().map(SentLine::from)) {
                Ok(()) => self.apps.taken(&mut collected, batch.end),
                Err(refused) if refused.code == ErrorCode::InvalidInput => {
                    self.apps.taken(&mut collected, batch.end);
                    self.apps.say_refused(collected.lines.get(batch).unwrap_or_default(), &refused.message);
                }
                Err(error) => {
                    tracing::warn!("logs not sent, trying again next turn: {}", error.message);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "shipping_tests.rs"]
mod tests;
