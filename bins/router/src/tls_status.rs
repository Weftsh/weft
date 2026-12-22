//! What stands between a host and its next certificate, as the router remembers it (decision 0210): the authority's
//! last refusal, and since when DNS has held the host back, so diagnose and domain status can say why it waits.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use weft_contracts::TlsHostStatus;
use weft_domain::Timestamp;
use weft_domain::certificate_orders::{HELD_AT_MOST, Leads, Refused, due};

use super::Certificates;
use super::tls_keep::wildcard_over;

/// While DNS does not say a host leads here, how long before looking it up again.
pub(crate) const DNS_RETRY: Duration = Duration::from_secs(20);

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

/// Where a host leads, from the addresses DNS gave it and those this router is reached at.
pub(crate) struct Looked {
    pub(crate) leads: Leads,
    pub(crate) resolved: Vec<IpAddr>,
    pub(crate) expected: BTreeSet<IpAddr>,
}

impl Looked {
    /// A host DNS is not asked about: one whose certificate is in force, or any at an authority that takes any name.
    pub(crate) const fn here() -> Self {
        Self { leads: Leads::Here, resolved: Vec::new(), expected: BTreeSet::new() }
    }

    /// Why `host` is not asked for yet.
    fn waiting(&self, host: &str) -> String {
        let why = if self.resolved.is_empty() {
            format!("{host}: waiting for DNS to resolve before asking the authority")
        } else {
            format!(
                "{host}: waiting for DNS to point here before asking the authority (resolves to {}; expected {})",
                joined(&self.resolved),
                joined(&self.expected)
            )
        };
        format!(
            "{why}; looking again in {}, and asking all the same after {}",
            said(DNS_RETRY),
            said(HELD_AT_MOST)
        )
    }
}

fn joined<'a>(addresses: impl IntoIterator<Item = &'a IpAddr>) -> String {
    addresses.into_iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

/// A host DNS holds back: since when, and what it said last.
struct Parked {
    since: Timestamp,
    detail: String,
    observed: Vec<IpAddr>,
    expected: Vec<IpAddr>,
}

/// What is done with a host now: the authority is asked for it, or it waits, with why where DNS holds it back.
pub(crate) enum Next {
    Ask,
    Wait(Option<String>),
}

/// One host that lacks a certificate, or whose certificate is to be renewed, and what became of it last.
struct Waits {
    /// The authority's last refusal, and its words.
    refused: Option<(Refused, String)>,
    parked: Option<Parked>,
    /// When it is next looked at; and when the authority is next asked, should DNS say what it said last.
    look_again: Timestamp,
    ask_at: Timestamp,
}

/// What the router remembers of each host it could not get a certificate for yet.
#[derive(Default)]
pub(crate) struct Pending(Mutex<HashMap<String, Waits>>);

impl Pending {
    fn with<T>(&self, read: impl FnOnce(&mut HashMap<String, Waits>) -> T) -> T {
        read(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Whether `host` was looked at too short a while ago to look again.
    pub(crate) fn rests(&self, host: &str, now: Timestamp) -> bool {
        self.with(|hosts| hosts.get(host).is_some_and(|waits| now < waits.look_again))
    }

    /// Judges `host`, whose certificate runs out at `certificate`, by where it leads.
    pub(crate) fn judge(
        &self,
        host: &str,
        certificate: Option<Timestamp>,
        looked: &Looked,
        now: Timestamp,
    ) -> Next {
        self.with(|hosts| {
            let before = hosts.remove(host);
            let (refused, parked) = before.map_or((None, None), |waits| (waits.refused, waits.parked));
            let since = parked.map(|parked| parked.since);
            let last = refused.as_ref().map(|(refused, _)| *refused);
            let ask_at = due(certificate, last, since, looked.leads, now);
            let parked = (looked.leads == Leads::Elsewhere).then(|| Parked {
                since: since.unwrap_or(now),
                detail: looked.waiting(host),
                observed: looked.resolved.clone(),
                expected: looked.expected.iter().copied().collect(),
            });
            let why = parked.as_ref().map(|parked| parked.detail.clone());
            let look_again = look_again(looked.leads, ask_at, now);
            hosts.insert(host.to_owned(), Waits { refused, parked, look_again, ask_at });
            if ask_at <= now { Next::Ask } else { Next::Wait(why) }
        })
    }

    /// The authority refused `host`, which led to `leads`, with `detail`: how long until it is asked again.
    pub(crate) fn refuse(
        &self,
        host: &str,
        certificate: Option<Timestamp>,
        leads: Leads,
        detail: String,
        now: Timestamp,
    ) -> Duration {
        self.with(|hosts| {
            let before = hosts.remove(host);
            let (refused, parked) = before.map_or((None, None), |waits| (waits.refused, waits.parked));
            let refused = Refused::after(refused.map(|(refused, _)| refused), leads, now);
            let ask_at = due(certificate, Some(refused), None, leads, now);
            let look_again = look_again(leads, ask_at, now);
            hosts.insert(
                host.to_owned(),
                Waits { refused: Some((refused, detail)), parked, look_again, ask_at },
            );
            ask_at.since(now)
        })
    }

    pub(crate) fn clear(&self, host: &str) {
        self.with(|hosts| hosts.remove(host));
    }

    /// Forgets every host that is not in both `before` and `now`.
    pub(crate) fn retain_still_asked(&self, before: &HashSet<String>, now: &HashSet<String>) {
        self.with(|hosts| hosts.retain(|host, _| before.contains(host) && now.contains(host)));
    }

    /// What stands between `host` and its next certificate; `None` while nothing does.
    fn trouble(&self, host: &str) -> Option<TlsHostStatus> {
        self.with(|hosts| {
            let waits = hosts.get(host)?;
            let words = |addresses: &[IpAddr]| addresses.iter().map(ToString::to_string).collect();
            let status = TlsHostStatus { host: host.to_owned(), ..TlsHostStatus::default() };
            match (&waits.parked, &waits.refused) {
                (Some(parked), refused) => Some(TlsHostStatus {
                    state: "waiting_dns".to_owned(),
                    // Asked for all the same, the authority may have seen what this server cannot.
                    detail: Some(refused.as_ref().map_or_else(
                        || parked.detail.clone(),
                        |(_, answer)| format!("{}; it last answered: {answer}", parked.detail),
                    )),
                    retry_at: Some(waits.look_again.as_millis()),
                    observed: words(&parked.observed),
                    expected: words(&parked.expected),
                    ..status
                }),
                (None, Some((refused, answer))) => Some(TlsHostStatus {
                    state: "refused".to_owned(),
                    detail: Some(answer.clone()),
                    failures: Some(refused.failures),
                    retry_at: Some(waits.ask_at.as_millis()),
                    ..status
                }),
                (None, None) => None,
            }
        })
    }
}

/// DNS may change what is due at any time; only a host known to lead here waits out its refusals.
fn look_again(leads: Leads, ask_at: Timestamp, now: Timestamp) -> Timestamp {
    if leads == Leads::Here { ask_at } else { ask_at.min(now.plus(DNS_RETRY)) }
}

impl Certificates {
    /// Each host's TLS/ACME standing for the agent to send on (decision 0210): `active` only while a certificate in
    /// force serves it, its own or a wildcard's, with what keeps it from its next one said beside it.
    pub fn status(&self, hosts: &[String], now: Timestamp) -> Vec<TlsHostStatus> {
        let of = |host: &String| {
            // The one served is whichever runs out last (`resolve`).
            let until = self.runs_out(host).max(self.wildcard_runs_out(host)).filter(|until| now < *until);
            let trouble = if self.covered(host, now) { None } else { self.pending.trouble(host) };
            let Some(until) = until else { return trouble };
            Some(TlsHostStatus {
                host: host.clone(),
                state: "active".to_owned(),
                not_after: Some(until.as_millis()),
                ..trouble.or_else(|| self.unkept(host)).unwrap_or_default()
            })
        };
        hosts.iter().filter_map(of).collect()
    }

    /// Why the certificate serving `host`, its own or a wildcard's, is in memory alone, where it is.
    fn unkept(&self, host: &str) -> Option<TlsHostStatus> {
        let loaded = self.loaded.read().unwrap_or_else(PoisonError::into_inner);
        let wildcard = wildcard_over(host);
        let unkept = |name: &str| loaded.get(name)?.unkept.as_ref();
        let unkept = unkept(host).or_else(|| unkept(wildcard.as_deref()?))?;
        Some(TlsHostStatus {
            detail: Some(unkept.why.clone()),
            retry_at: Some(unkept.again.as_millis()),
            ..TlsHostStatus::default()
        })
    }
}
