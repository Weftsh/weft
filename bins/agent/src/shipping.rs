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

use super::build_logs::line_ends;
use super::{Apps, split_id};
use crate::kept_file::read_if_there;

/// The most bytes of lines one call carries, as the wire writes them: half of what the control plane reads of a call,
/// so a thousand long lines are sent in several and never refused for their size.
const MOST_BYTES: usize = 1024 * 1024;

/// What the agent's own note about lines it stopped sending starts with, so one refused in turn makes no other.
const REFUSED: &str = "weft: the control plane does not take";

/// New log lines, and what is remembered as they are taken.
pub(crate) struct Collected {
    pub(crate) lines: Vec<AgentLogLine>,
    /// Each with how many of the lines, from the first, must have been taken for it, in that order: those not
    /// remembered yet.
    marks: VecDeque<(usize, Mark)>,
    /// How many of the lines have been taken.
    taken: usize,
    /// Which output of each process was read, of those it began while this agent ran.
    begun: BTreeMap<String, u64>,
    /// The outputs none of was read this turn, whose place is kept: a frozen app's go on where they were once it is
    /// woken, and none is known while the runtime does not say what runs.
    held: BTreeSet<String>,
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

impl Collected {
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

/// How often it is said that minutes of the access log cannot be read, however many they are.
const SAY_UNREAD_EVERY_MS: u64 = 60_000;

/// The oldest minutes of the access log the router left beside the agent (decision 0059): each file with its lines, of
/// the process `access` whatever it says. A file that is not a minute's lines is sent as nothing and removed with the
/// rest. One that cannot be read stays for the next turn, and takes no other's place in this one.
fn access_minutes(apps: &Apps, now_ms: u64) -> Vec<(PathBuf, Vec<AgentLogLine>)> {
    let Ok(entries) = std::fs::read_dir(apps.data_dir.join(ACCESS_LOG_DIR)) else { return Vec::new() };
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
    let lines = |file: &Path, held: Option<Vec<u8>>| {
        let Some(minute) = held.and_then(|b| serde_json::from_slice::<Vec<AgentLogLine>>(&b).ok()) else {
            let path = file.display().to_string();
            if apps.is_to_say(&["removed unsent", &path]) {
                tracing::warn!(%path, "a file is not a minute of the access log: it is removed unsent");
            }
            return Vec::new();
        };
        minute.into_iter().map(|line| AgentLogLine { process: ACCESS_PROCESS.to_owned(), ..line }).collect()
    };
    let (mut minutes, mut unread) = (Vec::new(), Vec::new());
    for file in files {
        if minutes.len() == ACCESS_MINUTES_A_TURN {
            break;
        }
        match read_if_there(&file) {
            Ok(held) => {
                let lines = lines(&file, held);
                minutes.push((file, lines));
            }
            Err(error) => unread.push((file, error)),
        }
    }
    // One line a minute, of the oldest: a turn comes each second, and a line in each would bury the rest of the journal.
    let mut said = apps.said_unread.lock().unwrap_or_else(PoisonError::into_inner);
    let lately = said.is_some_and(|at| now_ms.abs_diff(at) < SAY_UNREAD_EVERY_MS);
    if let Some((file, error)) = unread.first().filter(|_| !lately) {
        *said = Some(now_ms);
        tracing::warn!(
            path = %file.display(),
            %error,
            unread = unread.len(),
            "cannot read a minute of the access log: it stays, and is sent once it can be read"
        );
    }
    minutes
}

impl Apps {
    /// What every process printed since it was last sent, line by line, with the revision's variables'
    /// values redacted, as the agent's own notes are. A line still being written waits for the next turn.
    pub(crate) fn collect_logs(&self, now_ms: u64) -> Collected {
        let begun = self.outputs.now();
        let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut notes = self.notes.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut envs = BTreeMap::new();
        for note in &mut notes {
            let of = (note.project.clone(), note.revision.clone());
            let env = envs.entry(of).or_insert_with(|| self.env(&note.project, &note.revision));
            note.text = redact(&note.text, secrets(env));
        }
        let listed = self.listed();
        let frozen = |id: &str| split_id(id).is_some_and(|(p, r, _)| self.is_frozen(p, r));
        let held = sent.keys().filter(|id| listed.is_none() || frozen(id)).cloned().collect();
        let mut collected = Collected { lines: Vec::new(), marks: VecDeque::new(), taken: 0, begun, held };
        for note in notes {
            collected.lines.push(note);
            collected.mark(Mark::Note);
        }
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
        for (file, lines) in access_minutes(self, now_ms) {
            collected.lines.extend(lines);
            collected.mark(Mark::Access(file));
        }
        collected
    }

    /// All of `collected` taken, as when every call was answered.
    #[cfg(test)]
    pub(crate) fn sent(&self, mut collected: Collected) {
        let all = collected.lines.len();
        self.taken(&mut collected, all);
    }

    /// Remembers that the first `count` of the lines collected have been taken: those not yet remembered join each
    /// project's whole log on this server (decision 0085), and none of them is sent again.
    pub(crate) fn taken(&self, collected: &mut Collected, count: usize) {
        let lines = collected.lines.get(collected.taken..count).unwrap_or_default();
        if let Err(error) = super::whole_log::keep(&self.data_dir, lines, self.now())
            && self.is_to_say(&["whole log", &error.to_string()])
        {
            tracing::warn!(
                %error,
                "a project's whole log on this server lacks lines the control plane took"
            );
        }
        collected.taken = count.max(collected.taken);
        let (mut notes, mut reached, mut builds) = (0, BTreeMap::new(), Vec::new());
        while let Some((_, mark)) = collected.marks.pop_front_if(|(after, _)| *after <= count) {
            match mark {
                Mark::Note => notes += 1,
                Mark::Reached(key, at) => {
                    reached.insert(key, at);
                }
                Mark::BuildDone(key) => builds.push(key),
                Mark::Access(file) => {
                    let path = file.display().to_string();
                    if let Err(error) = std::fs::remove_file(&file)
                        && self.is_to_say(&["sent but stays", &path, &error.to_string()])
                    {
                        tracing::warn!(%path, %error, "a minute of the access log was sent but stays");
                    }
                }
            }
        }
        if !reached.is_empty() || !builds.is_empty() {
            // But of a process that began another output meanwhile, whose first lines would be passed over.
            let now = self.outputs.now();
            reached.retain(|key, _| now.get(key) == collected.begun.get(key));
            self.sent.lock().unwrap_or_else(PoisonError::into_inner).extend(reached);
            self.build_logs.forget(&builds);
            self.remember();
        }
        let mut waiting = self.notes.lock().unwrap_or_else(PoisonError::into_inner);
        let taken = notes.min(waiting.len());
        waiting.drain(..taken);
    }

    /// Forgets how far the output of processes and builds that are gone was sent.
    fn forget_gone(&self, collected: &Collected) {
        let reached = |mark: &(usize, Mark)| match &mark.1 {
            Mark::Reached(key, _) => Some(key.clone()),
            Mark::Note | Mark::BuildDone(_) | Mark::Access(_) => None,
        };
        let here: BTreeSet<String> = collected.marks.iter().filter_map(reached).collect();
        let now = self.outputs.now();
        let kept = |key: &String| {
            here.contains(key) || collected.held.contains(key) || now.get(key) != collected.begun.get(key)
        };
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).retain(|key, _| kept(key));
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
            tracing::warn!(
                project,
                revision,
                lines = count,
                reason = why,
                "the control plane does not take some lines printed here; this server's whole log has them"
            );
            self.note(project, revision, "weft", said);
        }
    }
}

impl Collected {
    /// Adds what `(text, next)`, read of `key`'s output from byte `from`, holds, redacted with `env`'s values.
    pub(crate) fn output(
        &mut self,
        key: &str,
        (project, revision, process): (&str, &str, &str),
        env: &BTreeMap<String, String>,
        (from, (text, next)): (u64, (String, u64)),
        at: u64,
    ) {
        let mut ends = line_ends(&text, from, next);
        for line in text.lines() {
            self.lines.push(AgentLogLine {
                project: project.to_owned(),
                revision: revision.to_owned(),
                process: process.to_owned(),
                at,
                text: redact(line, secrets(env)),
            });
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
                    if self.apps.is_to_say(&["logs not sent", &error.message]) {
                        // Of a call that holds what the apps printed.
                        tracing::warn!(reason = %error.message, "logs not sent, trying again next turn");
                    }
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "shipping_tests.rs"]
mod tests;
