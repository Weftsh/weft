//! Tokens for agents (decision 0030): made by a person or the operator for one project, previews or
//! production, for a number of days; listed without the token; revoked at once. And who any token is: the
//! one place a token becomes a caller.

use weft_domain::{
    AgentGrant, AgentScope, ApiToken, Caller, ClientAccess, ClientGrant, DEFAULT_DAYS, ProjectSlug, Reach,
    TeamId, Through, check_token_name, expires_at,
};
use weft_ports::{Clock, Ids, InvitationStore, Tokens};

use crate::accounts::{AccountError, Accounts};

/// What a person asks for when they make an agent a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgentToken {
    pub name: String,
    pub project: ProjectSlug,
    /// `previews` or `production`; previews when not said.
    pub reach: Option<String>,
    /// How many days it works for; `DEFAULT_DAYS` when not said.
    pub days: Option<u64>,
}

/// Who holds a token that works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub team: TeamId,
    pub caller: Caller,
    /// The MCP client that acts as `caller` with it, when it was given to one.
    pub through: Option<Through>,
}

impl<S: InvitationStore, T: Tokens + ?Sized, C: Clock + ?Sized, I: Ids + ?Sized> Accounts<'_, S, T, C, I> {
    /// Makes a token for an agent, for whoever `by` is; the token is returned this once, with what was kept.
    pub async fn make_agent_token(
        &self,
        team: &TeamId,
        by: &Caller,
        new: NewAgentToken,
    ) -> Result<(String, ApiToken), AccountError> {
        let login = match by {
            Caller::Operator => None,
            Caller::Member(login) if self.lists(team, login).await? => Some(login.clone()),
            Caller::Member(login) => return Err(AccountError::NotAMember(login.clone())),
            Caller::Agent { .. } | Caller::Reader { .. } | Caller::Demo => {
                return Err(AccountError::AgentsCannotMakeTokens);
            }
            Caller::App(_) => return Err(AccountError::AppsCannotMakeTokens),
        };
        check_token_name(&new.name)?;
        let reach = new.reach.as_deref().map_or(Ok(Reach::Previews), Reach::parse)?;
        let now = self.clock.now();
        let expires_at = expires_at(now, new.days.unwrap_or(DEFAULT_DAYS))?;
        let token = self.tokens.issue();
        let kept = ApiToken {
            id: self.ids.next("tok"),
            team: team.clone(),
            digest: self.tokens.digest(&token),
            login,
            created_at: now,
            expires_at,
            agent: Some(AgentGrant { name: new.name, scope: AgentScope { project: new.project, reach } }),
            client: None,
        };
        // Not kept: removed from the team since it was looked at above.
        if !self.store.add_token(kept.clone()).await?
            && let Some(login) = kept.login
        {
            return Err(AccountError::NotAMember(login));
        }
        Ok((token, kept))
    }

    /// Who a token is, and the team it acts for (decision 0041): a member by their personal token, an MCP client they let in
    /// to read alone, which is never them (decision 0241), or an agent within its scope. `None` for a token never issued or revoked, one that has run out (decision 0066), or one
    /// whose person has left its team.
    pub async fn caller_for(&self, token: &str) -> Result<Option<(TeamId, Caller)>, AccountError> {
        Ok(self.holder_of(token).await?.map(|held| (held.team, held.caller)))
    }

    /// The same, with the MCP client a member's token was given to.
    pub async fn holder_of(&self, token: &str) -> Result<Option<Holder>, AccountError> {
        let Some(found) = self.store.token(&self.tokens.digest(token)).await? else { return Ok(None) };
        if !found.works_at(self.clock.now()) {
            return Ok(None);
        }
        if let Some(login) = &found.login
            && !self.lists(&found.team, login).await?
        {
            return Ok(None);
        }
        let ApiToken { id, team, agent, client, login: of, .. } = found;
        if let Some(AgentGrant { name, scope }) = agent {
            return Ok(Some(Holder { team, caller: Caller::Agent { id, name, of, scope }, through: None }));
        }
        let Some(of) = of else { return Ok(None) };
        let (caller, through) = match client {
            Some(ClientGrant { name: client, access: ClientAccess::Read(reads) }) => {
                (Caller::Reader { id, client, of, reads }, None)
            }
            Some(ClientGrant { name: client, access: ClientAccess::Full }) => {
                (Caller::Member(of), Some(Through { client, token_id: id }))
            }
            None => (Caller::Member(of), None),
        };
        Ok(Some(Holder { team, caller, through }))
    }

    /// The team's tokens, by id: never the token itself.
    pub async fn tokens(&self, team: &TeamId) -> Result<Vec<ApiToken>, AccountError> {
        Ok(self.store.tokens(team).await?)
    }

    /// Stops one of the team's tokens on its next request; whether it had one with that id.
    pub async fn revoke_token(&self, team: &TeamId, id: &str) -> Result<bool, AccountError> {
        Ok(self.store.revoke_token(team, id).await?)
    }
}

#[cfg(test)]
#[path = "agent_tokens_tests.rs"]
mod tests;
