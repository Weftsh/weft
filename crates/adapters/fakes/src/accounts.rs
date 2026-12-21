use std::collections::BTreeMap;
use std::sync::Mutex;

use weft_domain::{ApiToken, GitHubLogin, Member, SignedIn, TeamId, Timestamp};
use weft_ports::{AccountStore, AccountStoreError};

use crate::lock;

/// Members, sessions and tokens in memory.
#[derive(Debug, Default)]
pub struct MemoryAccounts {
    members: Mutex<BTreeMap<(TeamId, GitHubLogin), Member>>,
    sessions: Mutex<BTreeMap<String, SignedIn>>,
    tokens: Mutex<BTreeMap<String, ApiToken>>,
}

impl AccountStore for MemoryAccounts {
    async fn add_member(&self, team: &TeamId, member: Member) -> Result<bool, AccountStoreError> {
        let mut members = lock(&self.members);
        let key = (team.clone(), member.login.clone());
        if members.contains_key(&key) {
            return Ok(false);
        }
        members.insert(key, member);
        Ok(true)
    }

    async fn remove_member(&self, team: &TeamId, login: &GitHubLogin) -> Result<bool, AccountStoreError> {
        Ok(lock(&self.members).remove(&(team.clone(), login.clone())).is_some())
    }

    async fn members(&self, team: &TeamId) -> Result<Vec<Member>, AccountStoreError> {
        Ok(lock(&self.members).iter().filter(|((t, _), _)| t == team).map(|(_, m)| m.clone()).collect())
    }

    async fn teams_of(&self, login: &GitHubLogin) -> Result<Vec<TeamId>, AccountStoreError> {
        let members = lock(&self.members);
        let mut teams: Vec<(&Member, &TeamId)> =
            members.iter().filter(|((_, l), _)| l == login).map(|((team, _), m)| (m, team)).collect();
        teams.sort_by(|a, b| (a.0.added_at, a.1).cmp(&(b.0.added_at, b.1)));
        Ok(teams.into_iter().map(|(_, team)| team.clone()).collect())
    }

    async fn start_session(&self, digest: &str, signed_in: SignedIn) -> Result<(), AccountStoreError> {
        lock(&self.sessions).insert(digest.to_owned(), signed_in);
        Ok(())
    }

    async fn session(&self, digest: &str) -> Result<Option<SignedIn>, AccountStoreError> {
        Ok(lock(&self.sessions).get(digest).cloned())
    }

    async fn end_session(&self, digest: &str) -> Result<(), AccountStoreError> {
        lock(&self.sessions).remove(digest);
        Ok(())
    }

    async fn forget_ended_sessions(&self, now: Timestamp) -> Result<u64, AccountStoreError> {
        let mut sessions = lock(&self.sessions);
        let before = sessions.len();
        sessions.retain(|_, session| session.until > now);
        Ok(u64::try_from(before - sessions.len()).unwrap_or(u64::MAX))
    }

    async fn add_token(&self, token: ApiToken) -> Result<(), AccountStoreError> {
        lock(&self.tokens).insert(token.digest.clone(), token);
        Ok(())
    }

    async fn token(&self, digest: &str) -> Result<Option<ApiToken>, AccountStoreError> {
        Ok(lock(&self.tokens).get(digest).cloned())
    }

    async fn tokens(&self, team: &TeamId) -> Result<Vec<ApiToken>, AccountStoreError> {
        let mut all: Vec<ApiToken> =
            lock(&self.tokens).values().filter(|token| &token.team == team).cloned().collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(all)
    }

    async fn revoke_token(&self, team: &TeamId, id: &str) -> Result<bool, AccountStoreError> {
        let mut tokens = lock(&self.tokens);
        let before = tokens.len();
        tokens.retain(|_, token| !(token.id == id && &token.team == team));
        Ok(tokens.len() < before)
    }
}

impl MemoryAccounts {
    /// Forgets the team's agent tokens for the project named `name`, for deleting it (decision 0193): left, one
    /// would reach a new project given the name.
    pub fn forget_agent_tokens(&self, team: &TeamId, name: &weft_domain::ProjectSlug) {
        lock(&self.tokens).retain(|_, token| {
            let of_project = token.agent.as_ref().is_some_and(|agent| &agent.scope.project == name);
            !(&token.team == team && of_project)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::account_store_contract!((MemoryAccounts::default(), ()));
}
