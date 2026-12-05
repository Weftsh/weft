//! Preview sessions at the router (PRD, "Zero-trust previews").
//!
//! A session is issued by the auth domain for one preview host and lasts about 12 hours. Revoking a person
//! (removed from the GitHub org, or from the project) invalidates every session they were issued before the
//! revocation; the control plane sends revocations to every router over the agent connection, and the router
//! checks each request against what it has received, with no call out, so previews stay protected when the
//! control plane is unreachable. `specs/tla/AuthSession.tla` models revocations racing requests.
//! Removal from a GitHub organisation, which GitHub tells nobody of, is seen at the next refresh instead: what GitHub
//! said counts for an hour (`REFRESH_WINDOW`, decision 0072, `specs/tla/MembershipRefresh.tla`).

use std::collections::BTreeMap;
use std::time::Duration;

use crate::time::Timestamp;

/// How long a session lasts, at the control plane and at the router; never extended, so a refresh signs in again.
pub const SESSION_LENGTH: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The GitHub login, lowercase.
    pub login: String,
    /// The one preview host it is good for.
    pub host: String,
    pub issued_at: Timestamp,
    pub expires_at: Timestamp,
}

impl Session {
    pub fn issue(login: &str, host: &str, now: Timestamp) -> Self {
        Self {
            login: login.to_ascii_lowercase(),
            host: host.to_ascii_lowercase(),
            issued_at: now,
            expires_at: now.plus(SESSION_LENGTH),
        }
    }
}

/// The revocations a router has received: per login, when the newest one was made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revocations(BTreeMap<String, Timestamp>);

impl Revocations {
    /// Revokes every session `login` was issued before `at`.
    pub fn revoke(&mut self, login: &str, at: Timestamp) {
        let entry = self.0.entry(login.to_ascii_lowercase()).or_insert(at);
        *entry = (*entry).max(at);
    }

    /// Takes in revocations from elsewhere (the control plane's latest list): nothing received is ever lost.
    pub fn merge(&mut self, other: &Self) {
        for (login, at) in &other.0 {
            self.revoke(login, *at);
        }
    }

    pub fn revokes(&self, session: &Session) -> bool {
        self.0.get(&session.login).is_some_and(|at| session.issued_at <= *at)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCheck {
    Valid,
    /// Sign in again.
    Expired,
    Revoked,
    /// A cookie for another preview: never accepted, so one preview cannot be used to reach another.
    WrongHost,
}

/// Checked on every request, before any policy decision or wake.
pub fn check_session(
    session: &Session,
    host: &str,
    now: Timestamp,
    revocations: &Revocations,
) -> SessionCheck {
    if !session.host.eq_ignore_ascii_case(host) {
        SessionCheck::WrongHost
    } else if revocations.revokes(session) {
        SessionCheck::Revoked
    } else if now >= session.expires_at {
        SessionCheck::Expired
    } else {
        SessionCheck::Valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "feature-x--shop.preview.test";

    fn at(hours: u64) -> Timestamp {
        Timestamp::from_millis(hours * 3_600_000)
    }

    #[test]
    fn accepts_a_fresh_session_on_its_own_host_only() {
        let session = Session::issue("Ada", HOST, at(1));
        let none = Revocations::default();
        assert_eq!(check_session(&session, HOST, at(2), &none), SessionCheck::Valid);
        assert_eq!(check_session(&session, "main--shop.preview.test", at(2), &none), SessionCheck::WrongHost);
        assert_eq!(check_session(&session, HOST, at(13), &none), SessionCheck::Expired);
    }

    #[test]
    fn denies_a_revoked_person_on_their_next_request() {
        let session = Session::issue("ada", HOST, at(1));
        let mut revocations = Revocations::default();
        revocations.revoke("ADA", at(3));
        assert_eq!(check_session(&session, HOST, at(3), &revocations), SessionCheck::Revoked);
    }

    #[test]
    fn lets_someone_sign_in_again_after_being_let_back_in() {
        let mut revocations = Revocations::default();
        revocations.revoke("ada", at(3));
        let later = Session::issue("ada", HOST, at(5));
        assert_eq!(check_session(&later, HOST, at(6), &revocations), SessionCheck::Valid);
    }

    #[test]
    fn never_forgets_a_revocation_when_merging_an_older_list() {
        let mut router = Revocations::default();
        router.revoke("ada", at(5));
        let mut stale = Revocations::default();
        stale.revoke("ada", at(2));
        router.merge(&stale);
        assert_eq!(
            check_session(&Session::issue("ada", HOST, at(4)), HOST, at(6), &router),
            SessionCheck::Revoked
        );
    }
}
