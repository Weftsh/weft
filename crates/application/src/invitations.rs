//! Asking someone onto a team (decision 0219). Where anyone may sign up, anyone may add any
//! login to a team of their own, so being added is an invitation there: nobody acts for a team, nor is anything they make
//! its, until they have said yes to it. Where only a member lets people in, being added is being a member.

use weft_domain::{
    Caller, GitHubAccount, GitHubLogin, GitHubUser, Invitation, Membership, TeamId, old_enough,
};
use weft_ports::{Clock, Ids, InvitationStore, Tokens};

use crate::accounts::{AccountError, Accounts};

/// What came of adding someone to a team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub login: GitHubLogin,
    /// False when they were on the team, or asked onto it, already.
    pub new: bool,
    /// Whether they are asked, and on the team once they say yes.
    pub invited: bool,
}

impl<S: InvitationStore, T: Tokens + ?Sized, C: Clock + ?Sized, I: Ids + ?Sized> Accounts<'_, S, T, C, I> {
    /// Adds `login` to `team`, as `by` asked. Open to sign-up they are only asked, unless it is the operator who adds
    /// them: whoever runs the control plane says who is on what there.
    pub async fn add_or_invite(
        &self,
        team: &TeamId,
        login: &str,
        by: &Caller,
    ) -> Result<Added, AccountError> {
        if !self.open_sign_up || *by == Caller::Operator {
            let (login, new) = self.add_member(team, login).await?;
            return Ok(Added { login, new, invited: false });
        }
        let login = GitHubLogin::parse(login)?;
        let invitation = Invitation {
            team: team.clone(),
            login: login.clone(),
            github_id: None,
            by: by.named(),
            at: self.clock.now(),
        };
        let new = self.store.invite(invitation).await?;
        let invited = new || self.store.invitations(team).await?.iter().any(|open| open.login == login);
        Ok(Added { login, new, invited })
    }

    /// Whom `team` has asked, and who have not said yet.
    pub async fn invitations(&self, team: &TeamId) -> Result<Vec<Invitation>, AccountError> {
        Ok(self.store.invitations(team).await?)
    }

    /// The teams `account` has been asked onto and has not answered, the one that asked first first.
    pub async fn invited(&self, account: &GitHubAccount) -> Result<Vec<Invitation>, AccountError> {
        Ok(self.store.invited(account).await?)
    }

    /// Puts `account` on a team it was asked onto; `None` when the invitation is no longer there. They act for the team
    /// they joined first, so someone on one already goes on acting for it.
    pub async fn join(
        &self,
        account: &GitHubAccount,
        team: &TeamId,
    ) -> Result<Option<Membership>, AccountError> {
        Ok(self.store.accept(account, team, self.clock.now()).await?)
    }

    /// The team someone on none makes of their own, or the one they are on: the same one however many of their requests
    /// ask at once, and never one they were removed from (`specs/tla/SignUp.tla`).
    pub async fn found(&self, user: &GitHubUser) -> Result<Membership, AccountError> {
        let account = user.account();
        if let Some(first) = self.store.memberships(&account).await?.into_iter().next() {
            return Ok(first);
        }
        if !self.open_sign_up {
            return Err(AccountError::NotAMember(user.login.clone()));
        }
        let now = self.clock.now();
        old_enough(&user.login, user.created_at, self.min_account_days, now)?;
        let fresh =
            TeamId::parse(&self.ids.next("team")).map_err(|e| AccountError::Unavailable(e.to_string()))?;
        Ok(self.store.found_team(&account, fresh, now).await?)
    }
}

#[cfg(test)]
#[path = "invitations_tests.rs"]
mod tests;
