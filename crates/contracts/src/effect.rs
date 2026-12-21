//! What calling an operation does to what it touches. Every operation says it (`Operation::effect`), so the hints an MCP
//! client is given about a tool (`mcp_annotations`) come from what the tool does, never from its method or from a word
//! in its name: a client may run a tool that only reads without asking, and ask before one that takes something away.

/// What an operation does, whether asking again does it again, and whether it reaches outside Weft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    pub does: Does,
    /// Asked the same again without an idempotency key, it happens again: another token, another build, another mail.
    pub every_time: bool,
    /// It asks or changes something that is not Weft's own (GitHub, a cloud account, a server, Stripe, DNS, a mailbox), or
    /// brings back words that somebody outside the team can write (a request in a log, a report of abuse), which an agent
    /// must not take for its user's.
    pub outside: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// Says how things stand, and gives nobody anything they could use elsewhere.
    Reads,
    /// Changes nothing, and answers a secret Weft keeps, or a link that opens something for whoever holds it.
    HandsOut,
    /// Adds something, and takes nothing away.
    Adds,
    /// Replaces or takes away what is there: a value, a setting, what production serves, a key in use, someone's access.
    /// What a command does is not known, so one is this too.
    Overwrites,
}

impl Effect {
    pub const READS: Self = Self::of(Does::Reads);
    pub const HANDS_OUT: Self = Self::of(Does::HandsOut);
    pub const ADDS: Self = Self::of(Does::Adds);
    pub const OVERWRITES: Self = Self::of(Does::Overwrites);

    const fn of(does: Does) -> Self {
        Self { does, every_time: false, outside: false }
    }

    /// It happens again each time it is asked.
    pub const fn every_time(self) -> Self {
        Self { every_time: true, ..self }
    }

    /// It reaches outside Weft, or brings back what somebody outside wrote.
    pub const fn outside(self) -> Self {
        Self { outside: true, ..self }
    }
}
