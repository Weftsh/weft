//! The audit trail (decisions 0029 and 0190): every change, by whom, as the operation and the path it named; a dry
//! run of one, or a removal of what was not there, written down as not done; a read that hands out a secret; and a
//! request refused, with why, written down as refused once a minute for each caller and operation, and for a caller at
//! most `REFUSALS_EACH` of them, then a word that there were more, so a script that loops cannot bury the log. Never a
//! body, so never a variable's value. A trail that cannot be written is logged: the request itself stands.

use weft_domain::{Activity, Caller, GitHubLogin, RateLimit, TeamId, Through};
use weft_ports::ActivityStore;

use crate::state::{AppState, Stores};

/// Marks a refused answer (403) with the refusal's own words, in the response's extensions, which never leave the
/// server: the activity log says why, as the caller was told.
#[derive(Debug, Clone)]
pub(crate) struct Refused(pub(crate) String);

/// What a request that succeeded named that its path does not say, in its answer's extensions: a copy of variables is
/// logged with the project they came from (`from blog`), a removed preview with its branch (`branch feature/login`).
#[derive(Debug, Clone)]
pub(crate) struct AlsoNamed(pub(crate) String);

/// What a request did, as the audit trail writes it.
pub(crate) enum Done {
    /// A change, or why it was `not` one (a dry run, a removal of what was not there), and what it named beside its
    /// path.
    Change { not: Option<&'static str>, also: String },
    /// A change that is made later, or not at all, and what the request began towards it.
    Begun(&'static str),
    /// A read that handed out a secret (`weft_contracts::secrets`): every other read reveals nothing a member cannot
    /// see, and is not written down.
    SecretRead,
    /// Refused, and why.
    Refused(String),
}

/// One request, as the trail names it: whose team, who asked, and the operation and path it named.
pub(crate) struct Asked<'a> {
    pub(crate) team: &'a TeamId,
    pub(crate) caller: &'a Caller,
    /// The MCP client that asked as `caller`, whose token it holds (decision 0161).
    pub(crate) through: Option<&'a Through>,
    pub(crate) operation: &'a str,
    pub(crate) path: &'a str,
}

/// The most refusals written down for one caller in a minute, whatever it asks for: an app's own key alone is refused a
/// hundred operations.
const REFUSALS_EACH: u32 = 5;

/// What stands in the log for the refusals past those.
const MORE_REFUSED: &str = "asked for more (refused)";

/// Writes down what `asked` did, unless it is a refusal and this control plane wrote enough of them for the same caller
/// within the minute.
pub(crate) async fn write<S: Stores>(state: &AppState<S>, asked: &Asked<'_>, done: Done) {
    let Asked { team, caller, through, operation, path } = asked;
    let (what, why, done) = match done {
        Done::Change { not: Some(why), also } => (format!("{operation} {path} ({why})"), also, false),
        Done::Change { not: None, also } => (format!("{operation} {path}"), also, true),
        Done::Begun(what) => (format!("{operation} {path} ({what})"), String::new(), true),
        Done::SecretRead => (format!("{operation} {path}"), String::new(), true),
        Done::Refused(why) => {
            let key = format!("{team}\n{}", caller.identity());
            let written = |key: String, most: u32| {
                let limit = RateLimit::new(most, 60).ok();
                limit.is_none_or(|limit| state.counted.refusals.take(key, &limit, state.clock.now()).is_ok())
            };
            if !written(format!("{key}\n{operation}"), 1) {
                return;
            }
            if written(key.clone(), REFUSALS_EACH) {
                (format!("{operation} {path} (refused)"), why, false)
            } else if written(format!("{key}\nmore"), 1) {
                let why = format!("refused more than {REFUSALS_EACH} different operations in a minute");
                (MORE_REFUSED.to_owned(), why, false)
            } else {
                return;
            }
        }
    };
    let by = by(caller, *through);
    record(state, Activity { team: (*team).clone(), at: state.clock.now(), by, what, why, done }).await;
}

/// Who did it, as the trail names them.
pub(crate) fn by(caller: &Caller, through: Option<&Through>) -> String {
    match through {
        Some(through) => format!("{}, through {through}", caller.named()),
        None => caller.named(),
    }
}

/// Writes down what `login` did on a page of this control plane's rather than by an operation of the contract, which no
/// layer sees: a token made for them, a team joined, an installation of the GitHub App connected. `what` follows their
/// name, as in "octocat joined the team", and holds no secret.
pub(crate) async fn on_a_page<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    login: &GitHubLogin,
    what: String,
) {
    let by = Caller::Member(login.clone()).named();
    let entry =
        Activity { team: team.clone(), at: state.clock.now(), by, what, why: String::new(), done: true };
    record(state, entry).await;
}

async fn record<S: Stores>(state: &AppState<S>, entry: Activity) {
    if let Err(error) = state.activity.record(entry).await {
        tracing::error!(%error, "the audit trail did not keep an entry");
    }
}
