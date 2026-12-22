//! What a client of MCP's newest revision is handed to bring back (decision 0238): the state of a question its person is
//! asked, and the name of a task it asks after. Both are signed under a key of their own, for the one bearer token they
//! were made for, so that nothing is kept of either here, and another token, of another team or of the same person, has no
//! use for one.

use std::time::Duration;

use serde_json::{Value, json};
use weft_application::IdempotencyError;
use weft_contracts::mcp::ToolCall;
use weft_contracts::mcp_tasks::{Following, GOOD_FOR_MS, Waited};
use weft_domain::{Caller, TeamId, Timestamp, base64url};

use super::codes::CONFIRMS;
use crate::state::{AppState, Stores};

/// How long a person has to answer.
const ANSWERED_WITHIN: Duration = Duration::from_secs(10 * 60);
const QUESTION: &str = "a question";
const TASK: &str = "a task";

/// Whose request it is, as its bearer token says, and the token.
#[derive(Clone, Copy)]
pub(super) struct Asker<'a> {
    pub team: &'a TeamId,
    pub caller: &'a Caller,
    pub token: &'a str,
}

impl Asker<'_> {
    /// `said`, for one purpose and this asker alone, as it is signed.
    fn words(&self, purpose: &str, said: &Value) -> Vec<u8> {
        json!([purpose, self.team.to_string(), self.caller.identity(), self.token, said])
            .to_string()
            .into_bytes()
    }

    fn sign<S: Stores>(&self, state: &AppState<S>, purpose: &str, said: &Value) -> String {
        base64url::encode(&state.macs.mcp_states.sign(&self.words(purpose, said)))
    }

    fn signed<S: Stores>(&self, state: &AppState<S>, purpose: &str, said: &Value, tag: &str) -> bool {
        base64url::decode(tag)
            .is_some_and(|tag| state.macs.mcp_states.verify(&self.words(purpose, said), &tag))
    }
}

/// What a question is about: this tool with these arguments, until then, once.
fn asked_of(call: &ToolCall, until: u64, once: &str) -> Value {
    json!([call.op.mcp_tool, call.arguments, until, once])
}

/// The state that goes with a question about `call`. It says nothing of the call, whose arguments may hold a secret: they
/// come again with the answer, and are signed over.
pub(super) fn question<S: Stores>(state: &AppState<S>, asker: &Asker<'_>, call: &ToolCall) -> String {
    let until = state.clock.now().plus(ANSWERED_WITHIN).as_millis();
    let once = state.ids.next("ask");
    let tag = asker.sign(state, QUESTION, &asked_of(call, until, &once));
    format!("{until}.{once}.{tag}")
}

/// Whether `call` brings back the state of a question about this very call, asked of this asker, still in time and never
/// used before; it is used from now on.
pub(super) async fn answered<S: Stores>(
    state: &AppState<S>,
    asker: &Asker<'_>,
    call: &ToolCall,
) -> Result<bool, IdempotencyError> {
    let mut parts = call.state.as_deref().unwrap_or_default().splitn(3, '.');
    let (Some(until), Some(once), Some(tag)) = (parts.next(), parts.next(), parts.next()) else {
        return Ok(false);
    };
    let Ok(until) = until.parse::<u64>() else { return Ok(false) };
    let ours = asker.signed(state, QUESTION, &asked_of(call, until, once), tag);
    if !ours || state.clock.now() > Timestamp::from_millis(until) {
        return Ok(false);
    }
    CONFIRMS.use_up(state, once).await
}

/// The name of a task that follows `following`, begun at `created`.
pub(super) fn task<S: Stores>(
    state: &AppState<S>,
    asker: &Asker<'_>,
    following: &Following,
    created: Timestamp,
) -> String {
    let waited = match following.waited {
        Waited::Deployment => "deployment",
        Waited::Run => "run",
    };
    let said = json!([waited, following.project, following.id, created.as_millis()]);
    let tag = asker.sign(state, TASK, &said);
    format!("{}.{tag}", base64url::encode(said.to_string().as_bytes()))
}

/// What the task `name` follows and when it began, where it was made for this asker and is not over.
pub(super) fn following<S: Stores>(
    state: &AppState<S>,
    asker: &Asker<'_>,
    name: &str,
) -> Option<(Following, Timestamp)> {
    let (said, tag) = name.split_once('.')?;
    let said: Value = serde_json::from_slice(&base64url::decode(said)?).ok()?;
    if !asker.signed(state, TASK, &said, tag) {
        return None;
    }
    let (waited, project, id, created): (String, String, String, u64) = serde_json::from_value(said).ok()?;
    let created = Timestamp::from_millis(created);
    if state.clock.now() > created.plus(Duration::from_millis(GOOD_FOR_MS)) {
        return None;
    }
    let waited = match waited.as_str() {
        "deployment" => Waited::Deployment,
        "run" => Waited::Run,
        _ => return None,
    };
    Some((Following { waited, project, id }, created))
}
