//! Build servers (decision 0094, `specs/tla/BuildServers.tla`): which of a team's servers build for the others, when
//! a deploy is built on one of them rather than on the server its app runs on, and what its deployment says when
//! the build server's build fails.

use crate::ids::ServerId;
use crate::job::STOPPED_RESPONDING;
use crate::placement::ServerLabel;
use crate::server::{Connection, ServerRecord, Standing};
use crate::time::Timestamp;

/// Whether `server` builds for its team's other servers at `now`: it stands active, is online, carries `build`,
/// and its agent said it builds ahead.
pub fn builds_for_others(server: &ServerRecord, now: Timestamp) -> bool {
    server.builds_ahead
        && server.standing == Standing::Active
        && server.labels.contains(&ServerLabel::build())
        && server.connection(now) == Connection::Online
}

/// Whether one of `team`'s servers other than `server` builds for the others at `now`.
pub fn build_server_online(server: &ServerId, team: &[ServerRecord], now: Timestamp) -> bool {
    team.iter().any(|other| &other.id != server && builds_for_others(other, now))
}

/// Whether the builds of the apps on `server` are made on one of its team's build servers at `now`: it does not
/// carry `build`, its team has its own bucket to hand the build over in, and another of the team's servers builds
/// for the others. A server not on record carries every label, and builds its own.
pub fn hands_builds_over(server: &ServerId, team: &[ServerRecord], bucket: bool, now: Timestamp) -> bool {
    bucket
        && team.iter().any(|record| &record.id == server && !record.labels.contains(&ServerLabel::build()))
        && build_server_online(server, team, now)
}

/// Why a prebuild failed, as `server` reported it: what its deployment says.
pub fn built_on(server: &ServerId, reason: &str) -> String {
    format!("built on {server}: {reason}")
}

/// What a deployment says of a prebuild that failed for `reason`: the build server's own words, or that the build
/// servers stopped responding when its last attempt ran out.
pub fn prebuild_failed(reason: &str) -> String {
    if reason == STOPPED_RESPONDING {
        "the build server stopped responding on every attempt".to_owned()
    } else {
        reason.to_owned()
    }
}

#[cfg(test)]
#[path = "prebuild_tests.rs"]
mod tests;
