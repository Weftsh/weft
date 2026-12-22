//! A signed-in client's tool call, and the tasks of one that waits (decision 0238): its person asked first where the call
//! cannot be taken back, then the API asked in process with the client's own token, so that every limit and every reach the
//! API holds a token to is held here too, for a call, for its retry and for each word on a task.

use axum::Router;
use serde_json::Value;
use weft_contracts::mcp::ToolCall;
use weft_contracts::mcp_elicitation::{Ask, Said};
use weft_contracts::mcp_tasks::{TaskCall, TaskMethod, Told};
use weft_contracts::{ApiError, ErrorCode};

use super::api_limits::hold_caller;
use super::mcp_http::{perform, read_api_answer};
use super::mcp_signed::{self as signed, Asker};
use crate::state::{AppState, Stores};

const SAID_NO: &str = "The person was asked and did not say yes, so nothing was done.";

/// Answers a tool's call.
pub(super) async fn answer<S: Stores>(
    state: &AppState<S>,
    api: Router,
    asker: &Asker<'_>,
    call: ToolCall,
) -> Value {
    let call = match settled(state, asker, call).await {
        Ok(call) => call,
        Err(answered) => return answered,
    };
    let outcome = perform(api, asker.token, call.op, &call.arguments).await;
    let started = outcome.as_ref().ok().and_then(|answered| call.started(answered));
    match started {
        Some(following) => {
            let now = state.clock.now();
            let task = signed::task(state, asker, &following, now);
            call.as_a_task(Told { task: &task, created: now, now })
        }
        None => call.finish(outcome),
    }
}

/// The call as its person said yes to it, or the answer to give in its place: the question, or that nothing was done.
async fn settled<S: Stores>(
    state: &AppState<S>,
    asker: &Asker<'_>,
    mut call: ToolCall,
) -> Result<ToolCall, Value> {
    let Some(ask) = call.ask.take() else { return Ok(call) };
    let again = match (ask.said(call.responses.as_ref()), &ask) {
        (Said::Nothing, _) => false,
        (Said::No, _) => return Err(call.did_nothing(SAID_NO)),
        // They went to a page: the client says they agreed to open it, never what they did there.
        (Said::Yes(_), Ask::Page { then, .. }) => {
            let why = format!(
                "This call did nothing. The person was sent to the dashboard to do it there: ask them whether they \
                 have, and `{then}` says how it stands."
            );
            return Err(call.did_nothing(&why));
        }
        (Said::Yes(chosen), Ask::Form { .. }) => match signed::answered(state, asker, &call).await {
            Ok(true) => {
                call.arguments.extend(chosen);
                return Ok(call);
            }
            Ok(false) => true,
            Err(error) => {
                return Err(call.finish(Err(ApiError::new(ErrorCode::Unavailable, error.to_string()))));
            }
        },
    };
    // A question asks the API for nothing, so it is counted here as a request of its caller's.
    if let Some(refused) = hold_caller(state, asker.team, asker.caller) {
        return Err(call.finish(read_api_answer(refused).await));
    }
    let question = matches!(ask, Ask::Form { .. }).then(|| signed::question(state, asker, &call));
    Err(call.asks(&ask, question.as_deref(), again))
}

/// How a task stands, read from the API as its asker may read it now.
pub(super) async fn task<S: Stores>(
    state: &AppState<S>,
    api: Router,
    asker: &Asker<'_>,
    task: TaskCall,
) -> Value {
    let name = task.task.clone();
    let Some((following, created)) = signed::following(state, asker, &name) else { return task.unknown() };
    if task.method == TaskMethod::Acknowledge {
        return task.acknowledged();
    }
    let Some(reader) = following.reader() else { return task.unknown() };
    match perform(api, asker.token, reader, &following.asked()).await {
        Ok(answered) => match following.standing(answered) {
            Some(standing) => {
                let told = Told { task: &name, created, now: state.clock.now() };
                task.stands(told, &following, standing)
            }
            None => task.unknown(),
        },
        Err(error) if error.code == ErrorCode::NotFound => task.unknown(),
        Err(error) => task.could_not(&error),
    }
}

#[cfg(test)]
#[path = "mcp_calls_tests.rs"]
mod tests;
