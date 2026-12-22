//! Which of a team's servers an address, or a router's key, is when more than one of them says it for its own: the one
//! that has said so longest, among those calling in (decision 0167). A server says both itself, so one taken over could
//! say another's, and call in more often than it: had the last to call been believed, every other server would check
//! that one's word against the wrong key, and take the liar's for it.

use core::net::IpAddr;

use crate::server::{AgentReport, Connection, ServerRecord, Standing};
use crate::time::Timestamp;

/// The address and the router's key a server last said, each with when it began to say it. A call that says neither
/// (an agent started before its server's names resolved) changes nothing here, so nobody takes its place meanwhile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Held {
    pub address: Option<(IpAddr, Timestamp)>,
    pub router_key: Option<(String, Timestamp)>,
}

impl Held {
    /// What a server holds from its agent's first call, at `at`.
    pub(crate) fn first(report: &AgentReport, at: Timestamp) -> Self {
        let router_key = report.router_key.clone().map(|key| (key, at));
        Self { address: report.address.map(|address| (address, at)), router_key }
    }

    /// What `record` holds once its agent's call at `now` says `address` and `router_key`: `record` as the call finds it.
    pub fn after(
        record: &ServerRecord,
        address: Option<IpAddr>,
        router_key: Option<&String>,
        now: Timestamp,
    ) -> Self {
        let (held, before) = (&record.held, record.last_seen);
        Self {
            address: kept(held.address.as_ref(), record.address.as_ref(), address.as_ref(), before, now),
            router_key: kept(held.router_key.as_ref(), record.router_key.as_ref(), router_key, before, now),
        }
    }
}

/// `held` once a call at `now` says `said`. A record that says something and holds nothing was written by an older release
/// beside this one (the migration gave every other what it holds): what it `before` said is as new as that `last` call.
fn kept<T: Clone + PartialEq>(
    held: Option<&(T, Timestamp)>,
    before: Option<&T>,
    said: Option<&T>,
    last: Timestamp,
    now: Timestamp,
) -> Option<(T, Timestamp)> {
    let Some(said) = said else { return held.cloned() };
    match held {
        Some((is, since)) if is == said => Some((said.clone(), *since)),
        None if before == Some(said) => Some((said.clone(), last)),
        _ => Some((said.clone(), now)),
    }
}

/// Since when `record` has said `says`. An older release beside this one changes what a server says and not what is
/// held: that is as new as its last call.
fn since<T: PartialEq>(record: &ServerRecord, held: Option<&(T, Timestamp)>, says: Option<&T>) -> Timestamp {
    match held {
        None => record.last_seen,
        Some((is, since)) if Some(is) == says => *since,
        Some(_) => record.last_seen,
    }
}

/// The server at `address` among a team's: of those that say it and have not been removed, one still calling before
/// one that is offline, then the one that has said it longest.
pub fn holder_of_address(address: IpAddr, among: &[ServerRecord], now: Timestamp) -> Option<&ServerRecord> {
    let address = address.to_canonical();
    first(among, now, |record| {
        let says = record.address.filter(|says| says.to_canonical() == address)?;
        Some(since(record, record.held.address.as_ref(), Some(&says)))
    })
}

/// The server among a team's whose router proves itself with `key`, judged as `holder_of_address` judges.
pub fn holder_of_key<'a>(key: &str, among: &'a [ServerRecord], now: Timestamp) -> Option<&'a ServerRecord> {
    first(among, now, |record| {
        let says = record.router_key.as_ref().filter(|says| *says == key)?;
        Some(since(record, record.held.router_key.as_ref(), Some(says)))
    })
}

fn first(
    among: &[ServerRecord],
    now: Timestamp,
    since: impl Fn(&ServerRecord) -> Option<Timestamp>,
) -> Option<&ServerRecord> {
    let live = among.iter().filter(|record| record.standing != Standing::Retired);
    live.filter_map(|record| Some((record, since(record)?)))
        .min_by_key(|(record, since)| {
            (record.connection(now) == Connection::Offline, *since, record.id.clone())
        })
        .map(|(record, _)| record)
}

impl ServerRecord {
    /// Where it is, unless another of its team's servers `among` is there.
    pub fn own_address(&self, among: &[Self], now: Timestamp) -> Option<IpAddr> {
        let holder = |address: &IpAddr| holder_of_address(*address, among, now);
        self.address.filter(|address| holder(address).is_none_or(|holder| holder.id == self.id))
    }

    /// The key its router proves itself with, unless it was removed or another of its team's servers `among` has it.
    pub fn own_router_key(&self, among: &[Self], now: Timestamp) -> Option<&str> {
        let key = self.router_key.as_deref()?;
        holder_of_key(key, among, now).filter(|holder| holder.id == self.id).map(|_| key)
    }
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
