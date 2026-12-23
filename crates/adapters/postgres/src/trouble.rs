//! Which kind of failure a store's error is, for whoever may not read its words: they can name a row or an address
//! (decision 0244). Read from the words, since that is what a store's error keeps of its cause (`Unavailable`).

use crate::PgStores;

/// What kept a call from its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Every connection there may be was in use for as long as a call waits for one.
    NoConnectionFree,
    /// Fewer were open than there may be, and the database gave no other in that time: it, or a pooler in front of it,
    /// allows fewer than the control plane was told, or does not answer.
    NoConnectionGiven,
    /// The database refused a connection outright, or one was lost.
    ConnectionRefused,
    /// Another call held the row or the team's lock for as long as this one waits.
    LockNotHad,
    /// Anything else, the database's or not.
    Other,
}

impl Trouble {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoConnectionFree => "no_connection_free",
            Self::NoConnectionGiven => "no_connection_given",
            Self::ConnectionRefused => "connection_refused",
            Self::LockNotHad => "lock_not_had",
            Self::Other => "other",
        }
    }
}

/// What Postgres, and PgBouncer in front of it, say as they refuse a connection.
const REFUSALS: [&str; 6] = [
    "error communicating with database",
    "too many connections for",
    "sorry, too many clients already",
    "remaining connection slots are reserved",
    "authentication failed for user",
    "terminating connection due to",
];

impl PgStores {
    /// Which kind of failure the error that says `said` is. Asked as the call fails: whether the pool was full is read
    /// now.
    #[must_use]
    pub fn trouble(&self, said: &str) -> Trouble {
        if said.contains(&sqlx::Error::PoolTimedOut.to_string()) {
            let full = self.pool.size() >= self.shares.all();
            return if full { Trouble::NoConnectionFree } else { Trouble::NoConnectionGiven };
        }
        if said.contains("due to lock timeout") || said.contains(crate::locks::STILL_CHANGING) {
            return Trouble::LockNotHad;
        }
        if REFUSALS.iter().any(|refusal| said.contains(refusal)) {
            return Trouble::ConnectionRefused;
        }
        Trouble::Other
    }
}
