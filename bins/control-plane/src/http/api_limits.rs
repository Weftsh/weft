//! Each caller of the API held to its rate once it is known (decision 0184): a person or an agent token by its own
//! limit and its team's people and agent tokens by the team's together, an app's own key by the apps' limit, and a
//! server's agent by its server's. A caller is counted before its team, so one that has used up its own share never
//! spends its team's. The operator's tokens are never counted. What is refused is answered 429, with how long to wait
//! in `Retry-After`.

use std::time::Duration;

use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use weft_contracts::ErrorCode;
use weft_domain::{Caller, ServerId, TeamId};

use super::Failure;
use crate::api_limits::rate_words;
use crate::state::{AppState, Stores};

/// A request from a person, an agent token or an app: `Some` refusal once the caller, or a person's or agent token's
/// team, has sent more than its limit.
pub(super) fn hold_caller<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    caller: &Caller,
) -> Option<Response> {
    if matches!(caller, Caller::Operator) {
        return None;
    }
    let now = state.clock.now();
    let limits = state.abuse.api;
    // An app's own key calls at its visitors' pace and is held to the apps' limit alone: its team's people are never
    // held back by what their apps send.
    let (own, each) = match caller {
        Caller::App(_) => (limits.app, "each app's own key"),
        _ => (limits.caller, "each person and agent token"),
    };
    if let Some(limit) = &own
        && let Err(wait) = state.counted.calls.take(caller.identity(), limit, now)
    {
        let rate = rate_words(limit);
        return Some(refused(wait, &format!("from {}: the API takes {rate} from {each}", caller.named())));
    }
    if matches!(caller, Caller::App(_)) {
        return None;
    }
    let limit = limits.team.as_ref()?;
    let wait = state.counted.calls.take(format!("team:{team}"), limit, now).err()?;
    let rate = rate_words(limit);
    Some(refused(
        wait,
        &format!("from {team}'s people and agent tokens together: the API takes {rate} from each team"),
    ))
}

/// A request from a server's agent: `Some` refusal once the server has sent more than its limit.
pub(super) fn hold_server<S: Stores>(state: &AppState<S>, server: &ServerId) -> Option<Response> {
    let limit = state.abuse.api.server.as_ref()?;
    let wait = state.counted.calls.take(format!("server:{server}"), limit, state.clock.now()).err()?;
    let rate = rate_words(limit);
    Some(refused(wait, &format!("from {server}'s agent: the API takes {rate} from each server's agent")))
}

/// 429, saying whose requests were too many and when to ask again, in whole seconds rounded up.
fn refused(wait: Duration, whose: &str) -> Response {
    let seconds = u64::try_from(wait.as_millis().div_ceil(1_000)).unwrap_or(u64::MAX).max(1);
    let when = if seconds == 1 { "1 second".to_owned() } else { format!("{seconds} seconds") };
    let message = format!("too many requests {whose} (decision 0184): try again in {when}");
    let mut response = Failure::new(ErrorCode::RateLimited, message).into_response();
    response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    response
}

#[cfg(test)]
#[path = "api_limits_tests.rs"]
mod tests;
