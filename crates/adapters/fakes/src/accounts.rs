use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_domain::{
    ApiToken, GitHubAccount, GitHubLogin, Invitation, Member, Membership, ProjectId, SignedIn, TeamId,
    Timestamp,
};
use weft_ports::{AccountStore, AccountStoreError, Removal};

use crate::lock;

#[path = "invitations.rs"]
mod invitations;

type Members = BTreeMap<(TeamId, GitHubLogin), Member>;
type Invitations = BTreeMap<(TeamId, GitHubLogin), Invitation>;

/// A read a test can have fail while every other works (`MemoryAccounts::fail_read`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountRead {
    Session,
    Members,
    Memberships,
    Named,
    Invited,
}

/// Members, sessions and tokens in memory. What takes more than one of its locks takes them in the order they are
/// here.
#[derive(Debug, Default)]
pub struct MemoryAccounts {
    sessions: Mutex<BTreeMap<String, SignedIn>>,
    members: Mutex<Members>,
    invitations: Mutex<Invitations>,
    tokens: Mutex<BTreeMap<String, ApiToken>>,
    founded: Mutex<BTreeSet<TeamId>>,
    named: Mutex<BTreeMap<(ProjectId, GitHubLogin), u64>>,
    failing: AtomicBool,
    failing_once: AtomicBool,
    failing_read: Mutex<Option<AccountRead>>,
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

/// Whether `team` lists `login`, or the account whose number is `id` under another.
fn lists(members: &Members, team: &TeamId, login: &GitHubLogin, id: Option<u64>) -> bool {
    let there = |m: &Member| id.is_some() && m.github_id == id;
    members.iter().any(|((of, name), m)| of == team && (name == login || there(m)))
}

impl MemoryAccounts {
    /// Makes asking which teams somebody is on or is asked onto, and ending a session, fail from now on.
    pub fn fail(&self) {
        self.failing.store(true, Ordering::SeqCst);
    }

    /// Makes the next of those fail, and the ones after it work.
    pub fn fail_once(&self) {
        self.failing_once.store(true, Ordering::SeqCst);
    }

    /// Makes `read`, and no other, fail from now on; `None` lets every read work again.
    pub fn fail_read(&self, read: impl Into<Option<AccountRead>>) {
        *lock(&self.failing_read) = read.into();
    }

    fn read(&self, read: AccountRead) -> Result<(), AccountStoreError> {
        if *lock(&self.failing_read) == Some(read) {
            return Err(AccountStoreError::Unavailable(format!(
                "the fake accounts were told to fail {read:?}"
            )));
        }
        Ok(())
    }

    fn reached(&self) -> Result<(), AccountStoreError> {
        if self.failing_once.swap(false, Ordering::SeqCst) || self.failing.load(Ordering::SeqCst) {
            return Err(AccountStoreError::Unavailable("the fake accounts were told to fail".to_owned()));
        }
        Ok(())
    }

    /// The account whose session under `login` still works at `at`, if one does.
    fn signed_in_as(&self, login: &GitHubLogin, at: Timestamp) -> Option<u64> {
        let sessions = lock(&self.sessions);
        let theirs = sessions.values().filter(|s| s.user.login == *login && at < s.until);
        theirs.max_by_key(|s| s.until).map(|s| s.user.id)
    }

    fn remove(&self, members: &mut Members, team: &TeamId, login: &GitHubLogin) -> bool {
        let key = (team.clone(), login.clone());
        let asked = lock(&self.invitations).remove(&key).is_some();
        lock(&self.tokens).retain(|_, token| token.team != *team || token.login.as_ref() != Some(login));
        members.remove(&key).is_some() || asked
    }
}

impl AccountStore for MemoryAccounts {
    async fn add_member(&self, team: &TeamId, member: Member) -> Result<bool, AccountStoreError> {
        let known = self.signed_in_as(&member.login, member.added_at);
        let mut members = lock(&self.members);
        let key = (team.clone(), member.login.clone());
        lock(&self.invitations).remove(&key);
        if lists(&members, team, &member.login, known) {
            return Ok(false);
        }
        members.insert(key, Member { github_id: known, ..member });
        Ok(true)
    }

    async fn remove_member(&self, team: &TeamId, login: &GitHubLogin) -> Result<bool, AccountStoreError> {
        Ok(self.remove(&mut lock(&self.members), team, login))
    }

    async fn remove_unless_last(
        &self,
        team: &TeamId,
        login: &GitHubLogin,
    ) -> Result<Removal, AccountStoreError> {
        let mut members = lock(&self.members);
        if members.keys().filter(|(of, _)| of == team).map(|(_, name)| name).eq([login]) {
            return Ok(Removal::Last);
        }
        Ok(if self.remove(&mut members, team, login) { Removal::Done } else { Removal::NotThere })
    }

    async fn members(&self, team: &TeamId) -> Result<Vec<Member>, AccountStoreError> {
        self.read(AccountRead::Members)?;
        Ok(lock(&self.members).iter().filter(|((t, _), _)| t == team).map(|(_, m)| m.clone()).collect())
    }

    async fn memberships(&self, account: &GitHubAccount) -> Result<Vec<Membership>, AccountStoreError> {
        self.reached()?;
        self.read(AccountRead::Memberships)?;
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
        self.read(AccountRead::Named)?;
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
        let account = signed_in.user.account();
        let mut members = lock(&self.members);
        for invitation in lock(&self.invitations).values_mut().filter(|i| i.is_for(&account)) {
            invitation.github_id = Some(account.id());
        }
        recognise(&mut members, &mut lock(&self.tokens), &account);
        sessions.insert(digest.to_owned(), signed_in);
        Ok(())
    }

    async fn session(&self, digest: &str) -> Result<Option<SignedIn>, AccountStoreError> {
        self.read(AccountRead::Session)?;
        Ok(lock(&self.sessions).get(digest).cloned())
    }

    async fn session_with_teams(
        &self,
        digest: &str,
    ) -> Result<Option<(SignedIn, Vec<Membership>)>, AccountStoreError> {
        self.reached()?;
        self.read(AccountRead::Session)?;
        self.read(AccountRead::Memberships)?;
        let sessions = lock(&self.sessions);
        let Some(session) = sessions.get(digest) else { return Ok(None) };
        Ok(Some((session.clone(), on_teams(&lock(&self.members), &session.user.account()))))
    }

    async fn end_session(&self, digest: &str) -> Result<(), AccountStoreError> {
        self.reached()?;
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
    weft_testkit::invitation_store_contract!((MemoryAccounts::default(), ()));
}
