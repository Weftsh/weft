//! An app's calls to its team's others (decision 0167), as the agent arranges them where the runtime gives apps
//! networks that can make them: the team's projects named in the hosts file; the caller ports of the revisions about to
//! start, given together so the router listens on them all in one look; the port of every revision neither routed here
//! nor running taken back; and each process started with its revision's port once the router listens on it.

use std::collections::BTreeSet;
use std::sync::PoisonError;

use weft_application::WantedProcess;
use weft_contracts::{AgentLogLine, RoutingTable};
use weft_ports::ProcessCalls;

use super::{Apps, split_id};

impl Apps {
    /// Names the team's projects, takes back the port of every revision `routed` does not hold and nothing of which
    /// runs (a frozen app keeps its own), and gives each revision `starting` its own. Returns what went wrong.
    pub(super) fn follow_calls<'a>(
        &self,
        table: &RoutingTable,
        routed: &BTreeSet<String>,
        starting: impl Iterator<Item = &'a str>,
    ) -> Vec<String> {
        if !self.runtime.takes_calls() {
            return Vec::new();
        }
        let mut problems = Vec::new();
        let projects = table.calls.iter().flat_map(|calls| calls.projects.iter().map(|p| p.name.as_str()));
        if let Err(why) = self.callers.name(projects) {
            problems.push(why);
        }
        // Not told what runs, it takes no port back: an app may be calling through it.
        let running: Option<BTreeSet<String>> = self.listed().map(|all| {
            let revision = |id: &str| split_id(id).map(|(_, revision, _)| revision.to_owned());
            all.iter().filter_map(|(id, _)| revision(id)).collect()
        });
        let routed: BTreeSet<&str> =
            routed.iter().filter_map(|key| key.rsplit_once('/').map(|(_, revision)| revision)).collect();
        let runs = |revision: &str| running.as_ref().is_none_or(|running| running.contains(revision));
        if let Err(why) = self.callers.keep_only(|revision| runs(revision) || routed.contains(revision)) {
            problems.push(why);
        }
        let taken = self.ports_in_use();
        for revision in starting.collect::<BTreeSet<_>>() {
            if let Err(why) = self.callers.give(revision, &taken) {
                problems.push(format!("{revision}: {why}"));
            }
        }
        problems
    }

    /// How `process` calls its team's other apps: none where the runtime cannot make the calls, and none, said in its
    /// log, when the router does not listen for them in time; it calls them once it next starts.
    pub(super) fn calls_for(&self, process: &WantedProcess) -> Option<ProcessCalls> {
        if !self.runtime.takes_calls() {
            return None;
        }
        let why = match self.callers.calls(&process.revision, &self.ports_in_use()) {
            Ok(calls) => return Some(calls),
            Err(why) => why,
        };
        let line = AgentLogLine {
            project: process.project.clone(),
            revision: process.revision.clone(),
            process: process.service.name.clone(),
            at: self.clock.now().as_millis(),
            text: format!(
                "weft: started without calls to the team's other apps, which it makes once it next starts: {why}"
            ),
        };
        self.notes.lock().unwrap_or_else(PoisonError::into_inner).push(line);
        None
    }

    /// Every port an app listens on, a frozen app will wake on, or a revision's calls reach the router on.
    pub(super) fn ports_in_use(&self) -> BTreeSet<u16> {
        let mut taken: BTreeSet<u16> = self.listening().values().map(|(_, port)| *port).collect();
        taken.extend(self.snapshots.ports());
        taken.extend(self.callers.ports());
        taken
    }
}

#[cfg(test)]
#[path = "calling_tests.rs"]
mod tests;
