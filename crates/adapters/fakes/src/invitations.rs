use weft_domain::{GitHubAccount, Invitation, Member, Membership, TeamId, Timestamp};
use weft_ports::{AccountStoreError, InvitationStore};

use super::{AccountRead, MemoryAccounts, lists};
use crate::lock;

impl InvitationStore for MemoryAccounts {
    async fn invite(&self, invitation: Invitation) -> Result<bool, AccountStoreError> {
        let github_id = self.signed_in_as(&invitation.login, invitation.at);
        let members = lock(&self.members);
        let mut invitations = lock(&self.invitations);
        let key = (invitation.team.clone(), invitation.login.clone());
        if lists(&members, &invitation.team, &invitation.login, github_id) || invitations.contains_key(&key) {
            return Ok(false);
        }
        invitations.insert(key, Invitation { github_id, ..invitation });
        Ok(true)
    }

    async fn invitations(&self, team: &TeamId) -> Result<Vec<Invitation>, AccountStoreError> {
        Ok(lock(&self.invitations).values().filter(|i| i.team == *team).cloned().collect())
    }

    async fn invited(&self, account: &GitHubAccount) -> Result<Vec<Invitation>, AccountStoreError> {
        self.reached()?;
        self.read(AccountRead::Invited)?;
        let members = lock(&self.members);
        let open =
            |i: &&Invitation| i.is_for(account) && !lists(&members, &i.team, &i.login, Some(account.id()));
        let mut theirs: Vec<Invitation> = lock(&self.invitations).values().filter(open).cloned().collect();
        theirs.sort_by(|a, b| (a.at, &a.team).cmp(&(b.at, &b.team)));
        Ok(theirs)
    }

    async fn accept(
        &self,
        account: &GitHubAccount,
        team: &TeamId,
        at: Timestamp,
    ) -> Result<Option<Membership>, AccountStoreError> {
        let mut members = lock(&self.members);
        let mut invitations = lock(&self.invitations);
        let found = invitations.iter().find(|((of, _), i)| of == team && i.is_for(account));
        let Some(key) = found.map(|(key, _)| key.clone()) else { return Ok(None) };
        invitations.remove(&key);
        let (login, github_id) = (account.login().clone(), Some(account.id()));
        if lists(&members, team, &login, github_id) {
            return Ok(None);
        }
        members
            .insert((team.clone(), login.clone()), Member { login: login.clone(), github_id, added_at: at });
        Ok(Some(Membership { team: team.clone(), login }))
    }
}
