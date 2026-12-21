//! Per-host TLS/ACME waits the router remembers (decision 0210): DNS waits (unset or pointing elsewhere) and ACME
//! refusals with their backoff, so diagnose and domain status can name the last error.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use weft_domain::Timestamp;

/// While a public name has no usable A/AAAA yet (or still points elsewhere), how long before looking it up again.
pub(crate) const DNS_RETRY: Duration = Duration::from_secs(20);

/// After refusals in a row: 30 s, then 1, 2, 5, 15 minutes, then an hour.
pub(crate) const RETRY_AFTER: [Duration; 6] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(3600),
];

/// How long to wait after `failures` refusals in a row (at least one).
pub(crate) fn retry_after(failures: u32) -> Duration {
    let step = usize::try_from(failures.saturating_sub(1)).unwrap_or(usize::MAX);
    RETRY_AFTER.get(step).or(RETRY_AFTER.last()).copied().unwrap_or(Duration::from_secs(3600))
}

/// A wait, for the log: `30 seconds`, `5 minutes`, `an hour`.
pub(crate) fn said(wait: Duration) -> String {
    let seconds = wait.as_secs();
    match seconds {
        3600 => "an hour".to_owned(),
        s if s % 60 == 0 && s >= 120 => format!("{} minutes", s / 60),
        60 => "a minute".to_owned(),
        s => format!("{s} seconds"),
    }
}

/// A host the authority refused: when to ask again, how many times in a row, and the last error text.
#[derive(Clone)]
pub(crate) struct Refusal {
    pub(crate) until: Timestamp,
    pub(crate) failures: u32,
    pub(crate) detail: String,
}

/// A public host waiting on DNS: when to look again, and why (no record, or pointing elsewhere).
#[derive(Clone)]
pub(crate) struct DnsWait {
    pub(crate) until: Timestamp,
    pub(crate) detail: String,
    pub(crate) observed: Vec<IpAddr>,
    pub(crate) expected: Vec<IpAddr>,
}

/// The maps certificates keep of refusals and DNS waits.
#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) refused: Mutex<HashMap<String, Refusal>>,
    pub(crate) waiting_dns: Mutex<HashMap<String, DnsWait>>,
}

impl Pending {
    pub(crate) fn refusal(&self, host: &str) -> Option<Refusal> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner).get(host).cloned()
    }

    pub(crate) fn dns_wait(&self, host: &str) -> Option<DnsWait> {
        self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner).get(host).cloned()
    }

    pub(crate) fn clear_ok(&self, host: &str) {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner).remove(host);
        self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner).remove(host);
    }

    pub(crate) fn wait_dns(
        &self,
        host: &str,
        now: Timestamp,
        detail: String,
        observed: Vec<IpAddr>,
        expected: &BTreeSet<IpAddr>,
    ) {
        self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner).insert(
            host.to_owned(),
            DnsWait {
                until: now.plus(DNS_RETRY),
                detail,
                observed,
                expected: expected.iter().copied().collect(),
            },
        );
    }

    pub(crate) fn clear_dns(&self, host: &str) {
        self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner).remove(host);
    }

    pub(crate) fn refuse(&self, host: &str, now: Timestamp, detail: String) -> (u32, Duration) {
        let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        let failures = refused.get(host).map_or(1, |refusal| refusal.failures.saturating_add(1));
        let wait = retry_after(failures);
        refused.insert(host.to_owned(), Refusal { until: now.plus(wait), failures, detail });
        (failures, wait)
    }

    pub(crate) fn retain_still_asked(&self, before: &HashSet<String>, now: &HashSet<String>) {
        let mut refused = self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        let mut waiting_dns = self.waiting_dns.lock().unwrap_or_else(PoisonError::into_inner);
        refused.retain(|host, _| before.contains(host) && now.contains(host));
        waiting_dns.retain(|host, _| before.contains(host) && now.contains(host));
    }
}
