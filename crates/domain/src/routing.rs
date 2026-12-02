//! What the router does with one request: access first, then the app's lifecycle state.
//!
//! Auth runs before wake, so an unauthenticated visitor or a bot never wakes a frozen preview and never
//! learns whether the app exists beyond the sign-in page.

use crate::access::{Decision, Denied};
use crate::lifecycle::{AppState, RequestHandling, on_request};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouterAction {
    Proxy,
    ProxyAndCancelFreeze,
    HoldAndWake,
    Hold,
    /// 503 with Retry-After.
    Unavailable,
    /// Redirect to the central auth domain.
    RedirectToSignIn,
    /// 403, with the reason in the page.
    Forbidden(Denied),
}

pub const fn route(decision: Decision, state: AppState) -> RouterAction {
    match decision {
        Decision::SignIn => RouterAction::RedirectToSignIn,
        Decision::Deny(denied) => RouterAction::Forbidden(denied),
        Decision::Allow(_) => match on_request(state) {
            RequestHandling::Serve => RouterAction::Proxy,
            RequestHandling::ServeAndCancelFreeze => RouterAction::ProxyAndCancelFreeze,
            RequestHandling::HoldAndWake => RouterAction::HoldAndWake,
            RequestHandling::Hold => RouterAction::Hold,
            RequestHandling::Unavailable => RouterAction::Unavailable,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::AllowedBy;

    const NOT_ALLOWED: [Decision; 3] =
        [Decision::SignIn, Decision::Deny(Denied::NotAllowed), Decision::Deny(Denied::LinkExpired)];

    #[test]
    fn never_wakes_or_reaches_an_app_for_a_visitor_who_is_not_allowed() {
        for decision in NOT_ALLOWED {
            for state in AppState::ALL {
                let action = route(decision, state);
                assert!(
                    matches!(action, RouterAction::RedirectToSignIn | RouterAction::Forbidden(_)),
                    "{decision:?} on {state} gave {action:?}"
                );
            }
        }
    }

    #[test]
    fn wakes_a_frozen_preview_for_an_allowed_visitor() {
        assert_eq!(
            route(Decision::Allow(AllowedBy::TeamMember), AppState::Frozen),
            RouterAction::HoldAndWake
        );
        assert_eq!(route(Decision::Allow(AllowedBy::BypassToken), AppState::Running), RouterAction::Proxy);
    }
}
