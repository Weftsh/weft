//! Where the team's members, sign-in sessions and personal API tokens are kept (decision 0013). Sessions
//! and tokens are kept as digests only.

use std::future::Future;

use weft_domain::{ApiToken, GitHubLogin, Member, SignedIn, TeamId};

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
/// - `session` and `token` find what was kept under a digest, or nothing.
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

    fn start_session(
        &self,
        digest: &str,
        signed_in: SignedIn,
    ) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    fn session(
        &self,
        digest: &str,
    ) -> impl Future<Output = Result<Option<SignedIn>, AccountStoreError>> + Send;

    fn add_token(&self, token: ApiToken) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    fn token(&self, digest: &str)
    -> impl Future<Output = Result<Option<ApiToken>, AccountStoreError>> + Send;
}
