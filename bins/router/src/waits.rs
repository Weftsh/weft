//! How long the router gives whoever is at the other end of a connection for each step of it. A client that says
//! nothing, or says it slowly, holds no connection open for ever; one that is only far away has the time it needs.
//! The limits are by the machine's own clock, so a machine that stops for as long takes a visitor for such a client: a
//! test that runs routers on a busy one, and is about none of these limits, gives them longer
//! (`RouterState::with_waits`).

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
}

impl Waits {
    /// What a server's router gives.
    pub(crate) const REAL: Self = Self {
        hello: Duration::from_secs(10),
        handshake: Duration::from_secs(10),
        head: Duration::from_secs(30),
        connect: Duration::from_secs(5),
    };

    /// `within` for every step.
    pub(crate) const fn all(within: Duration) -> Self {
        Self { hello: within, handshake: within, head: within, connect: within }
    }
}
