//! The operations that hand out a secret Weft keeps, and whether a browser's session is given it (decision 0042). The
//! control plane refuses a session what this list says, the activity log writes each of them down (decision 0190), and
//! the TypeScript SDK gives the dashboard no route to what a session is refused. A test reads every answer's schema for
//! a field that reads like a secret, so an operation that hands one out is either here or said there to hand out none.

/// An operation that hands out a secret Weft keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandsOut {
    pub operation: &'static str,
    /// What it hands out, in a sentence's words.
    pub what: &'static str,
    pub to_a_session: ToASession,
}

/// Whether a browser's session is given it. A session is a cookie, which a script on the dashboard's own page, or
/// whoever sits at a browser left signed in, can use without ever holding a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToASession {
    /// It is, for this reason.
    Given(&'static str),
    /// It is not: what to run instead, with a token of one's own.
    Refused { instead: &'static str },
}

pub const HANDS_OUT: &[HandsOut] = &[
    HandsOut {
        operation: "env.pull",
        what: "a project's variables",
        to_a_session: ToASession::Refused { instead: "weft env pull" },
    },
    HandsOut {
        operation: "env.export",
        what: "the key of an export of a project's variables",
        to_a_session: ToASession::Given(
            "the key opens only the file mailed to an address the team confirmed, which no answer carries (decision 0200)",
        ),
    },
    HandsOut {
        operation: "servers.install_script",
        what: "a server's install script, with the key that enrols it",
        to_a_session: ToASession::Given(
            "a person connecting a server copies it from the dashboard, and the key it holds is that server's alone",
        ),
    },
];

/// What the operation `id` hands out, if it hands out a secret.
pub fn handed_out_by(id: &str) -> Option<&'static HandsOut> {
    HANDS_OUT.iter().find(|out| out.operation == id)
}

/// Whether the operation `id` is refused to a browser's session, and what to run instead.
pub fn refused_to_a_session(id: &str) -> Option<(&'static HandsOut, &'static str)> {
    handed_out_by(id).and_then(|out| match out.to_a_session {
        ToASession::Refused { instead } => Some((out, instead)),
        ToASession::Given(_) => None,
    })
}

/// The inputs that are a secret of somebody's: what is put before a person, or kept, of a call never says one.
const SECRET_INPUTS: &[(&str, &str)] = &[
    ("clouds.connect", "token"),
    ("clouds.sizes_for_token", "token"),
    ("env.set", "value"),
    ("import.vercel", "vercel_token"),
    ("marketplace.backup_config", "secret"),
    ("servers.install", "password"),
    ("storage.connect", "secret_access_key"),
];

/// Whether what the operation `id` takes as `input` is a secret.
pub fn is_secret(id: &str, input: &str) -> bool {
    SECRET_INPUTS.contains(&(id, input))
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
