//! The apps whose next deploy finds too little memory on every server of their team, as this control plane's last pass of
//! the moves loop left them, by team: what its autoscaler counts as waiting for a server, where a new one helps (decision
//! 0257). Every control plane passes every half minute, so each holds its own, and each pass replaces what the one before
//! it left.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use weft_application::StillShort;
use weft_domain::TeamId;

use crate::stranded::Stranded;

/// What this control plane's autoscaler counts as waiting for a server, beside the deploys that wait.
#[derive(Debug, Default)]
pub(crate) struct WithoutServer {
    /// The apps failed servers hold (decision 0177), by the failover.
    pub(crate) stranded: Stranded,
    /// Those that have grown out of every server, by the moves loop.
    pub(crate) still_short: ShortApps,
}

#[derive(Debug, Default)]
pub(crate) struct ShortApps(Mutex<BTreeMap<TeamId, Vec<StillShort>>>);

impl ShortApps {
    /// What a pass `left` of each team, in place of what the pass before it left.
    pub(crate) fn keep(&self, left: BTreeMap<TeamId, Vec<StillShort>>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = left;
    }

    /// `team`'s, the one that waits longest first.
    pub(crate) fn of(&self, team: &TeamId) -> Vec<StillShort> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(team).cloned().unwrap_or_default()
    }
}
