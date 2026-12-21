//! Who has been asked onto a team, and has not said yet (decision 0219): kept by what keeps
//! the members (`AccountStore`), as saying yes makes a member in the same step.

use std::future::Future;

use weft_domain::{GitHubAccount, Invitation, Membership, TeamId, Timestamp};

use crate::{AccountStore, AccountStoreError};

/// Invitations to teams.
///
/// - `invite` says whether it is new: a login on the team, or asked already, is not asked again. As with a member, a
///   login with a session that still works then is that session's account, and any other is the first account to sign
///   in under it from then on.
/// - `invitations` lists a team's open ones by login, and `invited` those `account` may take up, oldest first.
/// - `accept` makes `account` a member of a team it was asked onto, and the invitation is gone in the same step; `None`
///   where there is none, so it can only be said yes to once, and not after it was taken back.
/// - `AccountStore::remove_member` takes one back, and `AccountStore::add_member` ends one, its login being a member.
pub trait InvitationStore: AccountStore {
    fn invite(&self, invitation: Invitation) -> impl Future<Output = Result<bool, AccountStoreError>> + Send;

    fn invitations(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<Invitation>, AccountStoreError>> + Send;

    fn invited(
        &self,
        account: &GitHubAccount,
    ) -> impl Future<Output = Result<Vec<Invitation>, AccountStoreError>> + Send;

    fn accept(
        &self,
        account: &GitHubAccount,
        team: &TeamId,
        at: Timestamp,
    ) -> impl Future<Output = Result<Option<Membership>, AccountStoreError>> + Send;
}
