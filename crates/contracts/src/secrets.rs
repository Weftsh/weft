//! The operations that hand out a secret Weft keeps, and whether a browser's session is given it (decision 0042); and the
//! changes no session may ask for. The control plane refuses a session what these lists say, the activity log writes each
//! secret handed out down (decision 0190), and the TypeScript SDK gives the dashboard no route to what a session is
//! refused. A test reads every answer's schema for a field that reads like a secret, so an operation that hands one out is
//! either here or said there to hand out none; and one that answers a token for the API is refused to a session. Another
//! holds decision 0042 to these lists.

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
        to_a_session: ToASession::Refused { instead: "weft servers install-script" },
    },
];

/// What the operation `id` hands out, if it hands out a secret.
pub fn handed_out_by(id: &str) -> Option<&'static HandsOut> {
    HANDS_OUT.iter().find(|out| out.operation == id)
}

/// A change no browser's session may ask for: what it makes goes on once the browser is closed, or reaches what a session
/// is never given. It is a change like any other to the activity log and to an MCP client, so it is not in `HANDS_OUT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoSession {
    pub operation: &'static str,
    /// What a session may not do, in a sentence's words.
    pub what: &'static str,
    /// What to run instead, with a token of one's own.
    pub instead: &'static str,
}

pub const NO_SESSION: &[NoSession] = &[
    // The token works for days after the session has ended, whoever holds it.
    NoSession { operation: "tokens.create", what: "make a token", instead: "weft tokens create" },
    // A command reads the variables it runs with, which `env.pull` keeps from a session.
    NoSession { operation: "runs.create", what: "run a command", instead: "weft run" },
    // Whoever is added sees and changes everything the team has. The dashboard has GitHub confirm who adds them first.
    NoSession { operation: "members.add", what: "add a member", instead: "weft members add" },
];

/// Why the operation `id` is refused to a browser's session, with what to run instead; `None` when it is not.
pub fn refused_to_a_session(id: &str) -> Option<String> {
    if let Some(NoSession { what, instead, .. }) = NO_SESSION.iter().find(|no| no.operation == id) {
        return Some(format!("a browser's session may not {what}: run `{instead}`"));
    }
    handed_out_by(id).and_then(|out| match out.to_a_session {
        ToASession::Refused { instead } => {
            Some(format!("a browser's session is not given {}: run `{instead}`", out.what))
        }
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
