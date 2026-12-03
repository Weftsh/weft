//! Tokens for agents (decision 0030): made by a person or the operator for one project, previews or
//! production, for a number of days; listed without the token; revoked at once. And who any token is: the
//! one place a token becomes a caller.

use weft_domain::{
    AgentGrant, AgentScope, ApiToken, Caller, DEFAULT_DAYS, ProjectSlug, Reach, TeamId, check_token_name,
    expires_at,
};
use weft_ports::{AccountStore, Clock, Ids, Tokens};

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

impl<S: AccountStore, T: Tokens + ?Sized, C: Clock + ?Sized, I: Ids + ?Sized> Accounts<'_, S, T, C, I> {
    /// Makes a token for an agent, for whoever `by` is; the token is returned this once, with what was kept.
    pub async fn make_agent_token(
        &self,
        team: &TeamId,
        by: &Caller,
        new: NewAgentToken,
    ) -> Result<(String, ApiToken), AccountError> {
        let login = match by {
            Caller::Operator => None,
            Caller::Member(login) if self.is_member(team, login).await? => Some(login.clone()),
            Caller::Member(login) => return Err(AccountError::NotAMember(login.clone())),
            Caller::Agent { .. } => return Err(AccountError::AgentsCannotMakeTokens),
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
            agent: Some(AgentGrant {
                name: new.name,
                scope: AgentScope { project: new.project, reach },
                expires_at,
            }),
        };
        self.store.add_token(kept.clone()).await?;
        Ok((token, kept))
    }

    /// Who a token is, and the team it acts for (decision 0041): a member by their personal token, or an agent
    /// within its scope. `None` for a token never issued or revoked, one whose person has left its team, or an
    /// agent's that has run out.
    pub async fn caller_for(&self, token: &str) -> Result<Option<(TeamId, Caller)>, AccountError> {
        let Some(found) = self.store.token(&self.tokens.digest(token)).await? else { return Ok(None) };
        if let Some(login) = &found.login
            && !self.is_member(&found.team, login).await?
        {
            return Ok(None);
        }
        let caller = match (found.agent, found.login) {
            (None, login) => login.map(Caller::Member),
            (Some(grant), of) if self.clock.now() < grant.expires_at => {
                Some(Caller::Agent { id: found.id, name: grant.name, of, scope: grant.scope })
            }
            (Some(_), _) => None,
        };
        Ok(caller.map(|caller| (found.team, caller)))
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
