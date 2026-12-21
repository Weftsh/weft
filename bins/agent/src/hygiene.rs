//! Server Hygiene & Patch Status (decision 0208): ship structured posture checks to the control plane. You own your
//! server's security; these checks are informational and never block deploys.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use weft_contracts::HygienePayload;
use weft_domain::Timestamp;

use crate::Agent;
use crate::hygiene_collect;

/// How often the host is probed and a report is sent.
const AT_LEAST_EVERY: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Default)]
pub(crate) struct HygieneSent(Mutex<Option<(HygienePayload, Timestamp)>>);

impl HygieneSent {
    fn due(&self, now: Timestamp) -> bool {
        let sent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match sent.as_ref() {
            None => true,
            Some((_, at)) => now.since(*at) >= AT_LEAST_EVERY,
        }
    }

    fn took(&self, payload: HygienePayload, now: Timestamp) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((payload, now));
    }
}

impl Agent {
    /// Probes the host at most twice an hour and ships the report. Called from house-keeping, not from sync,
    /// so apt / sshd probes never delay a claim or a build going live.
    pub(crate) fn ship_hygiene(&self) {
        let now = self.apps.now();
        if !self.hygiene.due(now) {
            return;
        }
        let payload = hygiene_collect::collect(&self.config.data_dir, now);
        match self.client.hygiene(&payload) {
            Ok(()) => self.hygiene.took(payload, now),
            Err(error) => {
                // Remember the attempt so a missing control plane does not re-run apt every claim.
                self.hygiene.took(payload, now);
                eprintln!("server hygiene was not sent, trying again later: {}", error.message);
            }
        }
    }
}
