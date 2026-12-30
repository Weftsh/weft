//! How long the router gives whoever is at the other end of a connection for each step of it. A client that says
//! nothing, or says it slowly, holds no connection open for ever; one that is only far away has the time it needs.
//! The limits are by the machine's own clock, so a machine that stops for as long takes a visitor for such a client. The
//! tests of this crate are given `OUTLASTS_A_HALT` for each, and one that is about a limit names its own
//! (`RouterState::with_waits`), as does a test elsewhere that is about none of them.

use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Waits {
    /// For a connection to send its ClientHello, and a passing server its header.
    pub(crate) hello: Duration,
    /// For its TLS handshake once its first bytes have come (`edge::open` waits for those): a client may send its
    /// ClientHello slowly, or never send its last message.
    pub(crate) handshake: Duration,
    /// For each request's head, from the moment the connection waits for one, so a connection idle between requests is
    /// closed after as long. A browser opens another for its next request, as it does for any server's.
    pub(crate) head: Duration,
    /// For another of the team's routers to take a connection, before it counts as not answering.
    pub(crate) connect: Duration,
    /// For a service on this server to take a connection. One that listens does at once, unless more wait than it has room
    /// for.
    pub(crate) service: Duration,
}

/// A limit no machine stands still for: what must come within one of the router's limits in a test comes within this.
#[cfg(test)]
pub(crate) const OUTLASTS_A_HALT: Duration = Duration::from_secs(600);

impl Waits {
    /// What a server's router gives.
    pub(crate) const REAL: Self = Self {
        hello: Duration::from_secs(10),
        handshake: Duration::from_secs(10),
        head: Duration::from_secs(30),
        connect: Duration::from_secs(5),
        service: Duration::from_secs(2),
    };

    /// What a router gives that was told nothing else.
    #[cfg(not(test))]
    pub(crate) const GIVEN: Self = Self::REAL;
    #[cfg(test)]
    pub(crate) const GIVEN: Self = Self::all(OUTLASTS_A_HALT);

    /// `within` for every step.
    pub(crate) const fn all(within: Duration) -> Self {
        Self { hello: within, handshake: within, head: within, connect: within, service: within }
    }
}
