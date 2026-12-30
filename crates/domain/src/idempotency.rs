//! Idempotency keys on writes (decision 0031): what a key may look like, and how long an answer is kept for
//! a retry. How two requests with one key are kept from both running is `specs/tla/Idempotency.tla`.

use std::time::Duration;

use crate::{Caller, TeamId};

/// How long a key's answer is kept: a retry within this replays it, one after runs as a new request.
pub const KEY_KEPT_FOR: Duration = Duration::from_secs(24 * 3600);

/// Whose idempotency keys a request's are: one caller's, on one team. It is made from both, so neither is left out: a
/// person on two teams is one caller, whose key on one says nothing of a request for the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotencyScope(String);

impl IdempotencyScope {
    pub fn of(team: &TeamId, caller: &Caller) -> Self {
        Self(match caller {
            Caller::Member(_) => format!("{team}/{}", caller.identity()),
            // One team's alone already: the operator's, a token's, an app's, which names its team, or the demo's.
            Caller::Operator
            | Caller::Agent { .. }
            | Caller::Reader { .. }
            | Caller::App(_)
            | Caller::Demo => caller.identity(),
        })
    }

    /// The codes an MCP client signs in with (decision 0161), each used once whoever sends it.
    pub fn used_codes() -> Self {
        Self("oauth-code".to_owned())
    }

    /// The codes `weft login` signs in with (decision 0013), used once in the same way.
    pub fn used_cli_codes() -> Self {
        Self("cli-code".to_owned())
    }

    /// What a person said yes to of an MCP client's (decision 0238), each yes used once in the same way.
    pub fn used_confirms() -> Self {
        Self("mcp-yes".to_owned())
    }

    /// What a person confirmed at GitHub (decision 0013), each request granted once in the same way.
    pub fn asked_at_github() -> Self {
        Self("asked-at-github".to_owned())
    }

    /// The days a team was said to be active (decision 0028), each taken once by one control plane.
    pub fn active_days() -> Self {
        Self("team-active".to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a key was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not an idempotency key: 1 to 255 visible ASCII characters, such as a UUID")]
pub struct IdempotencyKeyError(pub String);

/// Whether `key` may be an idempotency key: 1 to 255 visible ASCII characters.
pub fn check_idempotency_key(key: &str) -> Result<(), IdempotencyKeyError> {
    if (1..=255).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()) {
        Ok(())
    } else {
        Err(IdempotencyKeyError(key.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_s_keys_on_two_teams_are_kept_apart_as_two_people_s_are() {
        let member = |login| Caller::Member(crate::GitHubLogin::parse(login).unwrap());
        let of = |team, caller: &Caller| IdempotencyScope::of(&TeamId::parse(team).unwrap(), caller);
        let (ada, bob) = (member("ada"), member("bob"));
        assert_eq!(of("team_a", &ada), of("team_a", &ada));
        assert_ne!(of("team_a", &ada), of("team_b", &ada));
        assert_ne!(of("team_a", &ada), of("team_a", &bob));
        assert_ne!(of("team_a", &ada), of("team_a", &Caller::Operator));
    }

    #[test]
    fn what_is_used_once_is_kept_apart_by_what_it_is() {
        let scopes = [
            IdempotencyScope::used_codes(),
            IdempotencyScope::used_cli_codes(),
            IdempotencyScope::used_confirms(),
            IdempotencyScope::asked_at_github(),
            IdempotencyScope::active_days(),
        ];
        let apart: std::collections::BTreeSet<&str> = scopes.iter().map(IdempotencyScope::as_str).collect();
        assert_eq!(apart.len(), scopes.len(), "{apart:?}");
    }

    #[test]
    fn takes_a_uuid_and_refuses_what_a_header_could_not_carry_whole() {
        assert_eq!(check_idempotency_key("6f1c2b0e-8d3a-4c55-9a77-0b2f8e1d4c3a"), Ok(()));
        assert_eq!(check_idempotency_key("deploy-42"), Ok(()));
        for bad in ["", "two words", "tab\there", "é", &"k".repeat(256)] {
            assert!(check_idempotency_key(bad).is_err(), "{bad:?}");
        }
    }
}
