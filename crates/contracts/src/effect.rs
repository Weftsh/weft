//! What calling an operation does to what it touches. Every operation says it (`Operation::effect`), so the hints an MCP
//! client is given about a tool (`mcp_annotations`) come from what the tool does, never from its method or from a word
//! in its name: a client may run a tool that only reads without asking, and ask before one that takes something away. The
//! dashboard is told it too (`OPERATIONS` in `web/sdk`), for the buttons it leaves to a person (`data-agent-confirm`).

/// What an operation does, whether asking again does it again, whether it reaches outside Weft, and whose words it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    pub does: Does,
    /// Asked the same again without an idempotency key, it happens again: another token, another build, another mail.
    pub every_time: bool,
    /// It asks or changes something that is not Weft's own (GitHub, a cloud account, a server, Stripe, DNS, a mailbox).
    pub outside: bool,
    /// Its answer holds words that somebody outside the team can write: a line of a log, a build's output, a commit's
    /// message, a file's name, a report of abuse. An agent must not take them for its user's, so `mcp` says so beside them.
    pub strangers: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// Says how things stand, and gives nobody anything they could use elsewhere.
    Reads,
    /// Changes nothing, and answers a link that opens something for whoever holds it, for as long as it is good.
    Links,
    /// Changes nothing, and answers a secret Weft keeps (`secrets::HANDS_OUT`).
    HandsOut,
    /// Adds something, and takes nothing away.
    Adds,
    /// Lets somebody in where they were not, or gives them what lets them in: a member, a token, a share link, a server the
    /// team's apps then go to with their variables, an address its alerts are mailed to.
    Opens,
    /// Replaces or takes away what is there: a value, a setting, what production serves, a key in use, someone's access.
    /// What a command does is not known, so one is this too.
    Overwrites,
}

impl Does {
    /// Whether it cannot be taken back once done: what was there is gone, a secret is out, somebody was let in. Asking a
    /// person first is worth it for these.
    pub const fn for_good(self) -> bool {
        matches!(self, Does::HandsOut | Does::Opens | Does::Overwrites)
    }

    /// As the dashboard is told it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Does::Reads => "reads",
            Does::Links => "links",
            Does::HandsOut => "hands_out",
            Does::Adds => "adds",
            Does::Opens => "opens",
            Does::Overwrites => "overwrites",
        }
    }
}

impl Effect {
    pub const READS: Self = Self::of(Does::Reads);
    pub const LINKS: Self = Self::of(Does::Links);
    pub const HANDS_OUT: Self = Self::of(Does::HandsOut);
    pub const ADDS: Self = Self::of(Does::Adds);
    pub const OPENS: Self = Self::of(Does::Opens);
    pub const OVERWRITES: Self = Self::of(Does::Overwrites);

    const fn of(does: Does) -> Self {
        Self { does, every_time: false, outside: false, strangers: false }
    }

    /// It happens again each time it is asked.
    pub const fn every_time(self) -> Self {
        Self { every_time: true, ..self }
    }

    /// It reaches outside Weft.
    pub const fn outside(self) -> Self {
        Self { outside: true, ..self }
    }

    /// Its answer holds words that somebody outside the team can write.
    pub const fn strangers(self) -> Self {
        Self { strangers: true, ..self }
    }
}
