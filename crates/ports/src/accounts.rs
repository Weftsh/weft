//! Where the team's members, sign-in sessions and API tokens are kept (decisions 0013, 0030). Sessions and
//! tokens are kept as digests only.

use std::future::Future;

use weft_domain::{ApiToken, GitHubLogin, Member, SignedIn, TeamId, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AccountStoreError {
    #[error("accounts are unavailable: {0}")]
    Unavailable(String),
}

/// Members, sessions and tokens.
///
/// - `add_member` says whether the login was new to the team; adding a member twice keeps the first.
/// - `members` lists a team's members by login; another team's are never among them.
/// - `remove_member` says whether the login was a member.
/// - `teams_of` lists the teams a login is a member of, the one it joined first first.
/// - `session` and `token` find what was kept under a digest, or nothing.
/// - `tokens` lists a team's tokens by id, and `revoke_token` forgets one of them; another team's are never
///   listed or revoked.
pub trait AccountStore: Send + Sync {
    fn add_member(
        &self,
        team: &TeamId,
        member: Member,
    ) -> impl Future<Output = Result<bool, AccountStoreError>> + Send;

    fn remove_member(
        &self,
        team: &TeamId,
        login: &GitHubLogin,
    ) -> impl Future<Output = Result<bool, AccountStoreError>> + Send;

    fn members(&self, team: &TeamId) -> impl Future<Output = Result<Vec<Member>, AccountStoreError>> + Send;

    fn teams_of(
        &self,
        login: &GitHubLogin,
    ) -> impl Future<Output = Result<Vec<TeamId>, AccountStoreError>> + Send;

    fn start_session(
        &self,
        digest: &str,
        signed_in: SignedIn,
    ) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    fn session(
        &self,
        digest: &str,
    ) -> impl Future<Output = Result<Option<SignedIn>, AccountStoreError>> + Send;

    /// Ends a session (signing out): its cookie stops working at once. Ending one that is not there is fine.
    fn end_session(&self, digest: &str) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    /// Forgets every session over by `now`, whoever's: one nobody signed out of would otherwise leave who it was, with
    /// their organisations and teams, for good. How many went.
    fn forget_ended_sessions(
        &self,
        now: Timestamp,
    ) -> impl Future<Output = Result<u64, AccountStoreError>> + Send;

    fn add_token(&self, token: ApiToken) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    fn token(&self, digest: &str)
    -> impl Future<Output = Result<Option<ApiToken>, AccountStoreError>> + Send;

    fn tokens(&self, team: &TeamId) -> impl Future<Output = Result<Vec<ApiToken>, AccountStoreError>> + Send;

    /// Forgets a token, so it is unknown from then on; whether the team had one with that id.
    fn revoke_token(
        &self,
        team: &TeamId,
        id: &str,
    ) -> impl Future<Output = Result<bool, AccountStoreError>> + Send;
}
