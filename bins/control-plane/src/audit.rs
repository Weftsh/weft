//! The audit trail (decisions 0029 and 0190): every change, by whom, as the operation and the path it named; a dry
//! run of one, written down as not done; a read that hands out a secret; and a request refused, with why, written
//! down as refused once a minute for each caller and operation, so a script that loops cannot push the team's
//! changes out of sight. Never a body, so never a variable's value. A trail that cannot be written is logged: the
//! request itself stands.

use weft_domain::{Activity, Caller, RateLimit, TeamId};
use weft_ports::ActivityStore;

use crate::state::{AppState, Stores};

/// Operations that hand out a secret, by id: a project's variables (`env.pull`), a one-time export key
/// (`env.export`, POST), and a server's install script with the key that enrols it. Every other read reveals
/// nothing a member cannot see, and is not written down.
pub(crate) const SECRET_READS: &[&str] = &["env.pull", "env.export", "servers.install_script"];

/// Marks a refused answer (403) with the refusal's own words, in the response's extensions, which never leave the
/// server: the activity log says why, as the caller was told.
#[derive(Debug, Clone)]
pub(crate) struct Refused(pub(crate) String);

/// What a request did, as the audit trail writes it.
pub(crate) enum Done {
    /// A change, or a dry run of one.
    Change { dry_run: bool },
    /// A read that handed out a secret.
    SecretRead,
    /// Refused, and why.
    Refused(String),
}

/// One request, as the trail names it: whose team, who asked, and the operation and path it named.
pub(crate) struct Asked<'a> {
    pub(crate) team: &'a TeamId,
    pub(crate) caller: &'a Caller,
    pub(crate) operation: &'a str,
    pub(crate) path: &'a str,
}

/// Writes down what `asked` did, unless it is a refusal this control plane wrote for the same caller and operation
/// within the minute.
pub(crate) async fn write<S: Stores>(state: &AppState<S>, asked: &Asked<'_>, done: Done) {
    let Asked { team, caller, operation, path } = asked;
    let (what, why, done) = match done {
        Done::Change { dry_run: true } => {
            (format!("{operation} {path} (dry run, not done)"), String::new(), false)
        }
        Done::Change { dry_run: false } | Done::SecretRead => {
            (format!("{operation} {path}"), String::new(), true)
        }
        Done::Refused(why) => {
            let key = format!("{team}\n{}\n{operation}", caller.identity());
            if once_a_minute()
                .is_some_and(|limit| state.refusals_written.take(key, &limit, state.clock.now()).is_err())
            {
                return;
            }
            (format!("{operation} {path} (refused)"), why, false)
        }
    };
    let entry =
        Activity { team: (*team).clone(), at: state.clock.now(), by: caller.named(), what, why, done };
    if let Err(error) = state.activity.record(entry).await {
        eprintln!("audit trail: {error}");
    }
}

/// One refusal written a minute, for each caller and operation.
fn once_a_minute() -> Option<RateLimit> {
    RateLimit::new(1, 60).ok()
}
