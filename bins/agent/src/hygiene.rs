//! Server Hygiene & Patch Status (decision 0212): ship structured posture checks to the control plane. You own your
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
    fn took(&self, payload: HygienePayload, now: Timestamp) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((payload, now));
    }

    /// Stamps an attempt so overlapping house-keeping ticks do not stack probes / POSTs.
    fn begin(&self, now: Timestamp) -> bool {
        let mut sent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match sent.as_ref() {
            Some((_, at)) if now.since(*at) < AT_LEAST_EVERY => false,
            _ => {
                let keep = sent.as_ref().map(|(p, _)| p.clone()).unwrap_or_else(empty_payload);
                *sent = Some((keep, now));
                true
            }
        }
    }
}

fn empty_payload() -> HygienePayload {
    HygienePayload {
        security_updates_pending: None,
        updates_pending: None,
        reboot_required: false,
        unattended_upgrades: weft_domain::UnattendedStanding::Unknown.as_str().to_owned(),
        ssh_password_auth: None,
        ssh_guard: None,
        firewall_active: None,
        tls_cert_expires_in_days: None,
        disk: None,
        agent_version: None,
        runtime_version: None,
        cve_summary: None,
    }
}

impl Agent {
    /// File-only host probes at most twice an hour; ships from house-keeping when idle, never from sync.
    pub(crate) fn ship_hygiene(&self) {
        let now = self.apps.now();
        if !self.hygiene.begin(now) {
            return;
        }
        let served: Vec<String> = self
            .last_routes()
            .iter()
            .flat_map(weft_contracts::RoutingTable::every_route)
            .map(|route| route.host.to_ascii_lowercase())
            .collect();
        let payload = hygiene_collect::collect(&self.config.data_dir, &served, self.floor.used(), now);
        match self.client.hygiene(&payload) {
            Ok(()) => self.hygiene.took(payload, now),
            Err(error) => {
                self.hygiene.took(payload, now);
                tracing::warn!(error = %error.message, "server hygiene was not sent, trying again later");
            }
        }
    }
}
