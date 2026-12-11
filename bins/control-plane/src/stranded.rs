//! The apps failed servers hold for want of a server fit for them, by team, as this control plane's last failover
//! pass left them (decision 0177): what its autoscaler counts as waiting for a server. Every control plane passes
//! every ten seconds, so each holds its own, and each pass replaces what the one before it left.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use weft_application::FailedOver;
use weft_domain::{Placement, TeamId};

#[derive(Debug, Default)]
pub(crate) struct Stranded(Mutex<BTreeMap<TeamId, Vec<Placement>>>);

impl Stranded {
    /// What `passed` left on failed servers, in place of what the pass before it left.
    pub(crate) fn keep(&self, passed: &[FailedOver]) {
        let mut stranded: BTreeMap<TeamId, Vec<Placement>> = BTreeMap::new();
        for failed in passed {
            let stayed = failed.stayed.iter().map(|(app, _)| app.clone());
            stranded.entry(failed.team.clone()).or_default().extend(stayed);
        }
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = stranded;
    }

    /// The apps `team`'s failed servers hold.
    pub(crate) fn of(&self, team: &TeamId) -> Vec<Placement> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(team).cloned().unwrap_or_default()
    }
}
