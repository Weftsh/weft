//! A server Weft makes in a customer's cloud, as `specs/tla/ServerLifecycle.tla` models it (decision 0038): from
//! the reservation that keeps the account under its limit to the machine's removal. `TRANSITIONS` is mirrored
//! 1:1 by the model's `Transitions`, and a conformance test fails if the two differ.
//!
//! The phase is read from the control plane's row for the server (`CloudServer`) and its server record:
//! a row with no machine id is a reservation; a row whose server never called in is booting; after that, the
//! record's standing says. A server whose first boot never calls in is given up on after `BOOT_DEADLINE`, and
//! a reservation whose provider answer was lost is settled by listing the provider after `RESERVATION_SETTLES`.

use std::time::Duration;

use crate::cloud::CloudServer;
use crate::server::{Connection, ServerRecord, Standing};
use crate::time::Timestamp;

/// How long a new machine has to call in before it is given up on, destroyed, and stops counting as booting.
pub const BOOT_DEADLINE: Duration = Duration::from_secs(15 * 60);

/// How long a reservation waits for its machine's id before the provider is listed to settle it: far longer
/// than a create call may take, so no answer can still be on its way.
pub const RESERVATION_SETTLES: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServerPhase {
    None,
    /// Counted against the account's limit; the provider has been asked, and its answer is not recorded yet.
    Reserved,
    /// The machine exists; its agent has not called in yet.
    Booting,
    Active,
    Draining,
    Retired,
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServerEvent {
    Reserve,
    Created,
    CreatedCalledIn,
    Rejected,
    Found,
    FoundCalledIn,
    NotFound,
    /// Made, then deleted at the provider, before its answer was settled.
    Vanished,
    CalledIn,
    Lost,
    Drain,
    Undrain,
    Emptied,
    Destroyed,
}

use ServerEvent as E;
use ServerPhase as P;

/// Every step between two phases.
pub const TRANSITIONS: &[(ServerPhase, ServerEvent, ServerPhase)] = &[
    (P::None, E::Reserve, P::Reserved),
    (P::Reserved, E::Created, P::Booting),
    (P::Reserved, E::CreatedCalledIn, P::Active),
    (P::Reserved, E::Rejected, P::None),
    (P::Reserved, E::Found, P::Booting),
    (P::Reserved, E::FoundCalledIn, P::Active),
    (P::Reserved, E::NotFound, P::None),
    (P::Reserved, E::Vanished, P::Gone),
    (P::Booting, E::CalledIn, P::Active),
    (P::Booting, E::Lost, P::Retired),
    (P::Active, E::Drain, P::Draining),
    (P::Draining, E::Undrain, P::Active),
    (P::Draining, E::Emptied, P::Retired),
    (P::Retired, E::Destroyed, P::Gone),
];

impl ServerPhase {
    pub const ALL: [Self; 7] =
        [Self::None, Self::Reserved, Self::Booting, Self::Active, Self::Draining, Self::Retired, Self::Gone];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Reserved => "reserved",
            Self::Booting => "booting",
            Self::Active => "active",
            Self::Draining => "draining",
            Self::Retired => "retired",
            Self::Gone => "gone",
        }
    }
}

impl ServerEvent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reserve => "reserve",
            Self::Created => "created",
            Self::CreatedCalledIn => "created_called_in",
            Self::Rejected => "rejected",
            Self::Found => "found",
            Self::FoundCalledIn => "found_called_in",
            Self::NotFound => "not_found",
            Self::Vanished => "vanished",
            Self::CalledIn => "called_in",
            Self::Lost => "lost",
            Self::Drain => "drain",
            Self::Undrain => "undrain",
            Self::Emptied => "emptied",
            Self::Destroyed => "destroyed",
        }
    }
}

/// The phase of a server Weft made, from its row and, once its agent has called in, its record.
pub fn phase_of(row: &CloudServer, record: Option<&ServerRecord>) -> ServerPhase {
    if row.machine.is_none() {
        return ServerPhase::Reserved;
    }
    match record.map(|r| r.standing) {
        None => ServerPhase::Booting,
        Some(Standing::Active) => ServerPhase::Active,
        Some(Standing::Draining) => ServerPhase::Draining,
        Some(Standing::Retired) => ServerPhase::Retired,
    }
}

/// Whether the provider should be listed to settle `row`'s reservation: its answer never came in time.
pub fn unsettled(row: &CloudServer, now: Timestamp) -> bool {
    row.machine.is_none() && settles_in(row, now).is_zero()
}

/// How long until `row`'s reservation, whose answer has not come, may be settled.
pub fn settles_in(row: &CloudServer, now: Timestamp) -> Duration {
    RESERVATION_SETTLES.saturating_sub(now.since(row.created_at))
}

/// Whether a reservation whose machine no list of the provider's shows is kept for what its `record` says. An agent
/// called in from that machine, so it was made, and an app may be placed on it: it is kept until it is retired. A
/// retired one runs nothing, and is kept only while its agent calls in, its machine there whatever the lists say.
pub fn kept_unlisted(record: Option<&ServerRecord>, now: Timestamp) -> bool {
    record.is_some_and(|r| r.standing != Standing::Retired || r.connection(now) == Connection::Online)
}

/// Whether `row`'s machine is past its boot deadline with no call from its agent: it is given up on.
pub fn lost(row: &CloudServer, record: Option<&ServerRecord>, now: Timestamp) -> bool {
    phase_of(row, record) == ServerPhase::Booting && now.since(row.created_at) >= BOOT_DEADLINE
}

/// The machine name Weft gives server `id` at the provider (host names take no underscores).
pub fn machine_name(id: &crate::ids::ServerId) -> String {
    format!("weft-{}", id.as_str().replace('_', "-"))
}

#[cfg(test)]
#[path = "server_phase_tests.rs"]
mod tests;
