//! Where the team's members, sign-in sessions and API tokens are kept (decisions 0013, 0030). Sessions and
//! tokens are kept as digests only.

use std::future::Future;

use weft_domain::{
    ApiToken, GitHubAccount, GitHubLogin, Member, Membership, ProjectId, SignedIn, TeamId, Timestamp,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AccountStoreError {
    #[error("accounts are unavailable: {0}")]
    Unavailable(String),
}

/// What asking for someone to be taken off a team came to (`AccountStore::remove_unless_last`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    Done,
    /// The login is nobody's on the team, and nobody it asked.
    NotThere,
    /// They are the only member: they stay, and nothing changed.
    Last,
}

/// Members, sessions and tokens.
///
/// A person is their GitHub account's id, and a login only a name (decision 0219): a member
/// is added by login, and is the first account to sign in under it from then on.
///
/// - `add_member` says whether the login was new to the team; adding a member twice keeps the first. A login with a
///   session that still works at `member.added_at` is that session's account from the start.
/// - `members` lists a team's members by login; another team's are never among them.
/// - `remove_member` says whether the login was a member, or asked to be (`InvitationStore`), and forgets in the same step every token kept under it for
///   that team, agents' that they made included: being added again brings none of them back.
/// - `remove_unless_last` does the same for anyone but the team's only member, judged in the step that removes: of
///   members removing each other at the same moment, one stays (`specs/tla/LastMember.tla`).
/// - `add_token` says whether it was kept: a member's is only while that login is on the team, however close to its
///   removal it is asked. The operator's have no login, and are always.
/// - `memberships` lists the teams an account is on, the one it joined first first: another account under a member's
///   login is on none.
/// - `found_team` makes `founder` the first member of a team of their own, unless they are on a team already, and
///   answers the team they are on: requests of one person at once answer the same one. The team is `TeamId::own`, or
///   `fresh` when that one was ever founded before: by an account that had the login, or by theirs, which somebody
///   has removed from it since.
/// - `start_session` keeps who signed in, and in the same step brings the members lists up to what GitHub said: the
///   account becomes the member added under its login who had not signed in, and one listed under a login it no
///   longer has is listed, with their tokens, under the one it has now.
/// - `is_named` says whether `account` is the person a project's policy means by its login: the first to ask, from
///   then on; `forget_named` forgets who that was, as the policy stops naming them.
/// - `session` and `token` find what was kept under a digest, or nothing.
/// - `session_with_teams` is `session` with the `memberships` of the account it is of, both as they stand at one moment:
///   the sign-in check of every request of a browser, so it is one read.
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

    fn remove_unless_last(
        &self,
        team: &TeamId,
        login: &GitHubLogin,
    ) -> impl Future<Output = Result<Removal, AccountStoreError>> + Send;

    fn members(&self, team: &TeamId) -> impl Future<Output = Result<Vec<Member>, AccountStoreError>> + Send;

    fn memberships(
        &self,
        account: &GitHubAccount,
    ) -> impl Future<Output = Result<Vec<Membership>, AccountStoreError>> + Send;

    fn found_team(
        &self,
        founder: &GitHubAccount,
        fresh: TeamId,
        at: Timestamp,
    ) -> impl Future<Output = Result<Membership, AccountStoreError>> + Send;

    fn is_named(
        &self,
        project: &ProjectId,
        account: &GitHubAccount,
    ) -> impl Future<Output = Result<bool, AccountStoreError>> + Send;

    fn forget_named(
        &self,
        project: &ProjectId,
        login: &GitHubLogin,
    ) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    fn start_session(
        &self,
        digest: &str,
        signed_in: SignedIn,
    ) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    fn session(
        &self,
        digest: &str,
    ) -> impl Future<Output = Result<Option<SignedIn>, AccountStoreError>> + Send;

    fn session_with_teams(
        &self,
        digest: &str,
    ) -> impl Future<Output = Result<Option<(SignedIn, Vec<Membership>)>, AccountStoreError>> + Send;

    /// Ends a session (signing out): its cookie stops working at once. Ending one that is not there is fine.
    fn end_session(&self, digest: &str) -> impl Future<Output = Result<(), AccountStoreError>> + Send;

    /// Forgets every session over by `now`, whoever's: one nobody signed out of would otherwise leave who it was, with
    /// their organisations and teams, for good. How many went.
    fn forget_ended_sessions(
        &self,
        now: Timestamp,
    ) -> impl Future<Output = Result<u64, AccountStoreError>> + Send;

    fn add_token(&self, token: ApiToken) -> impl Future<Output = Result<bool, AccountStoreError>> + Send;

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
