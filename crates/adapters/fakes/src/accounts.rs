use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::{
    ApiToken, GitHubAccount, GitHubLogin, Member, Membership, ProjectId, SignedIn, TeamId, Timestamp,
};
use weft_ports::{AccountStore, AccountStoreError};

use crate::lock;

type Members = BTreeMap<(TeamId, GitHubLogin), Member>;

/// Members, sessions and tokens in memory. What takes more than one of its locks takes them in the order they are
/// here.
#[derive(Debug, Default)]
pub struct MemoryAccounts {
    sessions: Mutex<BTreeMap<String, SignedIn>>,
    members: Mutex<Members>,
    tokens: Mutex<BTreeMap<String, ApiToken>>,
    founded: Mutex<BTreeSet<TeamId>>,
    named: Mutex<BTreeMap<(ProjectId, GitHubLogin), u64>>,
}

/// The teams `account` is on, the one it joined first first.
fn on_teams(members: &Members, account: &GitHubAccount) -> Vec<Membership> {
    let mut found: Vec<(&TeamId, &Member)> =
        members.iter().filter(|(_, m)| m.is(account)).map(|((team, _), m)| (team, m)).collect();
    found.sort_by(|a, b| (a.1.added_at, a.0).cmp(&(b.1.added_at, b.0)));
    found.into_iter().map(|(team, m)| Membership { team: team.clone(), login: m.login.clone() }).collect()
}

/// Lists `account` under the login it has now wherever it is listed under one it had, with the tokens it made there,
/// and makes it the member of any team that added its login and has not seen it yet.
fn recognise(members: &mut Members, tokens: &mut BTreeMap<String, ApiToken>, account: &GitHubAccount) {
    let id = Some(account.id());
    let before: Vec<(TeamId, GitHubLogin)> = members
        .iter()
        .filter(|((_, l), m)| m.github_id == id && l != account.login())
        .map(|(k, _)| k.clone())
        .collect();
    for (team, old) in before {
        let now = (team.clone(), account.login().clone());
        // Somebody else's, who has not signed in since they lost the login: theirs stays, and so does this one.
        if members.get(&now).is_some_and(|other| other.github_id.is_some()) {
            continue;
        }
        let Some(member) = members.remove(&(team.clone(), old.clone())) else { continue };
        members.insert(now, Member { login: account.login().clone(), ..member });
        for token in tokens.values_mut().filter(|t| t.team == team && t.login.as_ref() == Some(&old)) {
            token.login = Some(account.login().clone());
        }
    }
    let seen: Vec<TeamId> =
        members.iter().filter(|(_, m)| m.github_id == id).map(|((team, _), _)| team.clone()).collect();
    for ((team, login), member) in members.iter_mut() {
        if login == account.login() && member.github_id.is_none() && !seen.contains(team) {
            member.github_id = id;
        }
    }
}

impl AccountStore for MemoryAccounts {
    async fn add_member(&self, team: &TeamId, member: Member) -> Result<bool, AccountStoreError> {
        let known = lock(&self.sessions)
            .values()
            .filter(|s| s.user.login == member.login && member.added_at < s.until)
            .max_by_key(|s| s.until)
            .map(|s| s.user.id);
        let mut members = lock(&self.members);
        let key = (team.clone(), member.login.clone());
        let there = |m: &Member| known.is_some() && m.github_id == known;
        if members.contains_key(&key) || members.iter().any(|((t, _), m)| t == team && there(m)) {
            return Ok(false);
        }
        members.insert(key, Member { github_id: known, ..member });
        Ok(true)
    }

    async fn remove_member(&self, team: &TeamId, login: &GitHubLogin) -> Result<bool, AccountStoreError> {
        let mut members = lock(&self.members);
        lock(&self.tokens).retain(|_, token| token.team != *team || token.login.as_ref() != Some(login));
        Ok(members.remove(&(team.clone(), login.clone())).is_some())
    }

    async fn members(&self, team: &TeamId) -> Result<Vec<Member>, AccountStoreError> {
        Ok(lock(&self.members).iter().filter(|((t, _), _)| t == team).map(|(_, m)| m.clone()).collect())
    }

    async fn memberships(&self, account: &GitHubAccount) -> Result<Vec<Membership>, AccountStoreError> {
        Ok(on_teams(&lock(&self.members), account))
    }

    async fn found_team(
        &self,
        founder: &GitHubAccount,
        fresh: TeamId,
        at: Timestamp,
    ) -> Result<Membership, AccountStoreError> {
        let mut members = lock(&self.members);
        if let Some(first) = on_teams(&members, founder).into_iter().next() {
            return Ok(first);
        }
        let own = TeamId::own(founder.login());
        let team = if lock(&self.founded).insert(own.clone()) { own } else { fresh };
        let login = founder.login().clone();
        let member = Member { login: login.clone(), github_id: Some(founder.id()), added_at: at };
        members.insert((team.clone(), login.clone()), member);
        Ok(Membership { team, login })
    }

    async fn is_named(
        &self,
        project: &ProjectId,
        account: &GitHubAccount,
    ) -> Result<bool, AccountStoreError> {
        let mut named = lock(&self.named);
        let key = (project.clone(), account.login().clone());
        Ok(*named.entry(key).or_insert_with(|| account.id()) == account.id())
    }

    async fn forget_named(&self, project: &ProjectId, login: &GitHubLogin) -> Result<(), AccountStoreError> {
        lock(&self.named).remove(&(project.clone(), login.clone()));
        Ok(())
    }

    async fn start_session(&self, digest: &str, signed_in: SignedIn) -> Result<(), AccountStoreError> {
        let mut sessions = lock(&self.sessions);
        recognise(&mut lock(&self.members), &mut lock(&self.tokens), &signed_in.user.account());
        sessions.insert(digest.to_owned(), signed_in);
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

    async fn add_token(&self, token: ApiToken) -> Result<bool, AccountStoreError> {
        let members = lock(&self.members);
        let of_nobody = |login: &GitHubLogin| !members.contains_key(&(token.team.clone(), login.clone()));
        if token.login.as_ref().is_some_and(of_nobody) {
            return Ok(false);
        }
        lock(&self.tokens).insert(token.digest.clone(), token);
        Ok(true)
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

    /// Forgets who the project's policy meant by each login it named, for deleting it.
    pub fn forget_named_in(&self, project: &ProjectId) {
        lock(&self.named).retain(|(of, _), _| of != project);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::account_store_contract!((MemoryAccounts::default(), ()));
}
