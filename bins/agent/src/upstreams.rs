//! The table of where each app listens, as the router reads it (`upstreams.json`). Many turns change it at once: each
//! changes what the agent knows, then writes all of it, one after another, so no table is older than one already written
//! and none loses another's change ("copies" in `specs/tla/AppTurns.tla`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{MutexGuard, PoisonError};

use weft_contracts::Upstreams;

use super::{Apps, down};

/// What was last written.
#[derive(Debug, Default)]
pub(super) struct Table {
    generation: u64,
    /// The ports it names: none is given to another app while the router sends visitors there.
    pub(super) ports: BTreeSet<u16>,
}

impl Apps {
    pub(super) fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the router where each app's healthy replicas listen, none the runtime has not listed running (`down`);
    /// the generation written, which grows with every write so the
    /// agent can tell when the router has loaded it.
    pub(super) fn write_upstreams(&self) -> Result<u64, String> {
        // Held until it is written: what is read below is newer than whatever was written before.
        let mut table = self.table();
        table.generation = (table.generation + 1).max(self.clock.now().as_millis());
        let generation = table.generation;
        let down = self.down().clone();
        let mut listening = self.listening().clone();
        listening.retain(|id, _| !down.contains(id));
        let mut upstreams: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (key, port) in listening.values() {
            upstreams.entry(key.clone()).or_default().push(format!("127.0.0.1:{port}"));
        }
        {
            let mut published = self.published_at();
            published.retain(|id, _| listening.contains_key(id));
            for id in listening.keys() {
                published.entry(id.clone()).or_insert(generation);
            }
        }
        down::send(&self.data_dir, &Upstreams { upstreams, generation, filled_disk: self.stopped_apps() })?;
        table.ports = listening.into_values().map(|(_, port)| port).collect();
        Ok(generation)
    }

    /// Whether what comes for `project`'s `revision` is answered with nothing started here but as the router asks: it has
    /// no web process, a replica of it listens, or it is frozen, and woken.
    pub(crate) fn answers(&self, project: &str, revision: &str) -> bool {
        self.spec(project, revision).is_some_and(|spec| {
            spec.web().is_none() || self.listens(project, revision) || self.is_frozen(project, revision)
        })
    }

    /// Takes back what another app's table may have told the router of `app`, which could not start whole.
    pub(super) fn unpublish(&self, app: &str) {
        if let Err(error) = self.write_upstreams() {
            let (project, revision) = app.split_once('/').unwrap_or_default();
            tracing::error!(project, revision, %error, "the router may still be told of an app that did not start");
        }
    }
}
