//! What stands between a host and its next certificate, as the router remembers it (decision 0210): the authority's
//! last refusal, and since when DNS has held the host back, so diagnose and domain status can say why it waits.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use weft_contracts::TlsHostStatus;
use weft_domain::Timestamp;
use weft_domain::certificate_orders::{Edge, HELD_AT_MOST, Leads, Refused, due};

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

/// Where a host leads, from the addresses it is at and those this router is reached at.
pub(crate) struct Looked {
    pub(crate) leads: Leads,
    /// The addresses it is at: as DNS says or, where Weft has `published` it, as the routing table does.
    pub(crate) at: Vec<IpAddr>,
    pub(crate) published: bool,
    pub(crate) expected: BTreeSet<IpAddr>,
    /// The server the table said the team's edge address is at, and whether the host leads to that address.
    pub(crate) edge_server: Option<String>,
    pub(crate) at_edge: bool,
}

impl Looked {
    /// A host DNS is not asked about: one whose certificate is in force, or any at an authority that takes any name.
    pub(crate) const fn here() -> Self {
        Self {
            leads: Leads::Here,
            at: Vec::new(),
            published: false,
            expected: BTreeSet::new(),
            edge_server: None,
            at_edge: false,
        }
    }

    fn edge(&self) -> Edge<'_> {
        Edge { server: self.edge_server.as_deref(), led_to: self.at_edge }
    }

    /// Whether where the host leads holds it back.
    fn is_elsewhere(&self) -> bool {
        self.leads == Leads::Elsewhere && !self.at_edge
    }

    /// DNS may change what is due at any time; only a host known to lead here waits out its refusals, and not one at the
    /// edge address, which its team may turn off.
    fn look_again(&self, ask_at: Timestamp, now: Timestamp) -> Timestamp {
        let known = self.leads == Leads::Here && !self.at_edge;
        if known { ask_at } else { ask_at.min(now.plus(DNS_RETRY)) }
    }

    /// Why the host is not asked for yet.
    fn waiting(&self) -> String {
        let why = if self.at.is_empty() {
            "waiting for DNS to resolve before asking the authority".to_owned()
        } else {
            let is_at = if self.published { "Weft has published it at" } else { "resolves to" };
            format!(
                "waiting for DNS to point here before asking the authority ({is_at} {}; expected {})",
                joined(&self.at),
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
    /// The server the edge address was said to be at when that was judged.
    edge_server: Option<String>,
}

/// What the router remembers of each host it could not get a certificate for yet.
#[derive(Default)]
pub(crate) struct Pending(Mutex<HashMap<String, Waits>>);

impl Pending {
    fn with<T>(&self, read: impl FnOnce(&mut HashMap<String, Waits>) -> T) -> T {
        read(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Whether `host` was looked at too short a while ago to look again. It never was once the edge address is said to be
    /// at another server, `edge_server`.
    pub(crate) fn rests(&self, host: &str, edge_server: Option<&str>, now: Timestamp) -> bool {
        self.with(|hosts| {
            hosts.get(host).is_some_and(|waits| {
                let moved = edge_server.is_some() && edge_server != waits.edge_server.as_deref();
                now < waits.look_again && !moved
            })
        })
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
            let last = refused.as_ref().map(|(refused, _)| refused);
            let ask_at = due(certificate, last, since, looked.leads, looked.edge(), now);
            let parked = looked.is_elsewhere().then(|| Parked {
                since: since.unwrap_or(now),
                detail: format!("{host}: {}", looked.waiting()),
                observed: looked.at.clone(),
                expected: looked.expected.iter().copied().collect(),
            });
            let why = parked.is_some().then(|| looked.waiting());
            let look_again = looked.look_again(ask_at, now);
            let edge_server = looked.edge_server.clone();
            hosts.insert(host.to_owned(), Waits { refused, parked, look_again, ask_at, edge_server });
            if ask_at <= now { Next::Ask } else { Next::Wait(why) }
        })
    }

    /// The authority refused `host`, as it was `looked` up, with `detail`: how long until it is asked again.
    pub(crate) fn refuse(
        &self,
        host: &str,
        certificate: Option<Timestamp>,
        looked: &Looked,
        detail: String,
        now: Timestamp,
    ) -> Duration {
        self.with(|hosts| {
            let before = hosts.remove(host);
            let (refused, parked) = before.map_or((None, None), |waits| (waits.refused, waits.parked));
            let before = refused.as_ref().map(|(refused, _)| refused);
            let refused = Refused::after(before, looked.leads, looked.edge(), now);
            let ask_at = due(certificate, Some(&refused), None, looked.leads, looked.edge(), now);
            let look_again = looked.look_again(ask_at, now);
            let edge_server = looked.edge_server.clone();
            let refused = Some((refused, detail));
            hosts.insert(host.to_owned(), Waits { refused, parked, look_again, ask_at, edge_server });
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
