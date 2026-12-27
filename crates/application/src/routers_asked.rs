//! The routers of servers whose agents are quiet, asked from outside as a visitor's request would come: how many at
//! once, in which order and how. For the failover (`crate::failover`), the offline look (`crate::offline`) and a team's
//! edge (`crate::edge_choosing`).

use core::net::IpAddr;
use std::collections::BTreeMap;

use weft_domain::failover::Unanswered;
use weft_domain::{Found, ServerRecord, TeamId};
use weft_ports::UptimeProbe;

/// The most routers one pass asks at once: each that is silent takes a socket for as long as the probe waits.
pub(crate) const MOST_ASKED: usize = 256;

/// `servers` in the order their routers are asked: each team's first, then each one's second and so on, so a team with a
/// great many silent servers waits for its own.
pub(crate) fn a_turn_each<'s>(servers: impl IntoIterator<Item = &'s ServerRecord>) -> Vec<&'s ServerRecord> {
    let mut of_team: BTreeMap<&TeamId, usize> = BTreeMap::new();
    let mut turns: Vec<(usize, &ServerRecord)> = Vec::new();
    for server in servers {
        let turn = of_team.entry(&server.team).or_default();
        turns.push((*turn, server));
        *turn += 1;
    }
    turns.sort_by_key(|(turn, _)| *turn);
    turns.into_iter().map(|(_, server)| server).collect()
}

/// Asks `server`'s router, through `probe`, for its address on port 80: any answer at all is one. Why none came, when
/// none did, in the probe's words; a server whose agent did not say where it is reached is never asked.
pub(crate) async fn ask_router<U: UptimeProbe + ?Sized>(
    probe: &U,
    server: &ServerRecord,
) -> Result<(), Unanswered> {
    let Some(address) = server.address else { return Err(Unanswered::NoAddress) };
    let url = match address {
        IpAddr::V4(address) => format!("http://{address}/"),
        IpAddr::V6(address) => format!("http://[{address}]/"),
    };
    match probe.check(&url).await {
        Found::Answered { .. } => Ok(()),
        Found::Failed { why, .. } => Err(Unanswered::Failed(why)),
    }
}
