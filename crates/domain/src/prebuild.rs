//! Build servers (decision 0094, `specs/tla/BuildServers.tla`): which of a team's servers build for the others, when
//! a deploy is built on one of them rather than on the server its app runs on, and what its deployment says when
//! the build server's build fails.

use crate::connect::known_to_differ;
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

/// Whether `builder` builds for the apps on `apps_server` at `now`: it is another server, builds for the others, and is
/// not known to have another kind of processor, on which the app's build may not run. Whether a prebuild is queued,
/// who may claim it and whether the deploy's job waits for it all ask this one question, so an app's server never
/// waits for a prebuild nobody may take.
pub fn may_build_for(builder: &ServerRecord, apps_server: &ServerRecord, now: Timestamp) -> bool {
    builder.id != apps_server.id
        && builds_for_others(builder, now)
        && !known_to_differ(builder.arch, apps_server.arch)
}

/// Whether `builder`, idle, builds a deploy of an app on `apps_server` at `now` while that server is at work on another
/// job (`at_work`, by the leases): the team has a bucket to hand the build over in, and `builder` may build for it. An
/// `apps_server` that carries `build` would build the deploy itself, so it is helped only by a server known to have its
/// kind of processor: both have said theirs, and it is the same.
pub fn may_build_for_busy(
    builder: &ServerRecord,
    apps_server: &ServerRecord,
    bucket: bool,
    at_work: bool,
    now: Timestamp,
) -> bool {
    let known_the_same = apps_server.arch.is_some() && builder.arch == apps_server.arch;
    bucket
        && at_work
        && may_build_for(builder, apps_server, now)
        && (known_the_same || !apps_server.labels.contains(&ServerLabel::build()))
}

/// Whether the builds of the apps on `server` are made on one of its team's build servers at `now`: it does not
/// carry `build`, its team has its own bucket to hand the build over in, and another of the team's servers may build
/// for it. A server not on record carries every label, and builds its own.
pub fn hands_builds_over(server: &ServerId, team: &[ServerRecord], bucket: bool, now: Timestamp) -> bool {
    let record = team.iter().find(|record| &record.id == server);
    bucket
        && record.is_some_and(|record| {
            !record.labels.contains(&ServerLabel::build())
                && team.iter().any(|other| may_build_for(other, record, now))
        })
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
