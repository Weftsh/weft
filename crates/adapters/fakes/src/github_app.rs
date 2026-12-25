//! Weft's GitHub App in memory (decision 0045): installations a test sets up, the repositories each covers, and
//! every token handed out, so a scenario can say which repository a build was given a token for, and which a
//! comment was written with. Installations'
//! links to teams are kept in `MemoryInstallations`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::{AccountKind, Installation, InstallationAccount, RepoRef, RepoToken, TeamId, Timestamp};
use weft_ports::{GitHubApp, GitHubError, InstallationStore, InstallationStoreError, InstalledRepo, Linked};

use crate::lock;

/// When every fake token runs out: an hour after the epoch's first day, which no test's clock reaches.
const EXPIRES: Timestamp = Timestamp::from_millis(90_000_000);

#[derive(Debug, Default)]
pub struct FakeGitHubApp {
    installations: Mutex<BTreeMap<u64, (InstallationAccount, Vec<InstalledRepo>)>>,
    /// Each repository's default branch, by full name, where a test named one other than `main`.
    default_branches: Mutex<BTreeMap<String, String>>,
    /// Every token given that reads a repository: the installation and the repository.
    given: Mutex<Vec<(u64, RepoRef)>>,
    /// Every token given that writes a repository's pull requests: the installation and the repository.
    comment_tokens: Mutex<Vec<(u64, RepoRef)>>,
    /// The events the App is subscribed to: none until a test says otherwise.
    events: Mutex<BTreeSet<String>>,
    /// Why GitHub does not say which, while a test has it so.
    events_withheld: Mutex<Option<GitHubError>>,
    /// How often it was asked for them.
    events_asked: Mutex<usize>,
    /// The installations GitHub does not answer about.
    silent: Mutex<BTreeSet<u64>>,
}

impl FakeGitHubApp {
    /// Installs the App as installation `id` on `account`, covering `repos` (`(full name, private)`).
    pub fn install(&self, id: u64, account: &str, kind: AccountKind, repos: &[(&str, bool)]) {
        let account = InstallationAccount { login: account.to_ascii_lowercase(), kind };
        let repos = repos
            .iter()
            .filter_map(|(name, private)| {
                Some(InstalledRepo {
                    repo: RepoRef::parse(name).ok()?,
                    private: *private,
                    default_branch: None,
                })
            })
            .collect();
        lock(&self.installations).insert(id, (account, repos));
    }

    /// Names `repo`'s default branch on GitHub; every repository's is `main` until a test says otherwise.
    pub fn name_default_branch(&self, repo: &str, branch: &str) {
        lock(&self.default_branches).insert(repo.to_ascii_lowercase(), branch.to_owned());
    }

    /// Subscribes the App to exactly `events`, as its settings on GitHub do.
    pub fn subscribe(&self, events: &[&str]) {
        *lock(&self.events) = events.iter().map(|event| (*event).to_owned()).collect();
    }

    /// Has GitHub answer `why` from now on when asked for the App's events.
    pub fn withhold_events(&self, why: GitHubError) {
        *lock(&self.events_withheld) = Some(why);
    }

    /// How often GitHub was asked for the App's events.
    pub fn times_asked_for_events(&self) -> usize {
        *lock(&self.events_asked)
    }

    /// Has GitHub not answer from now on when asked about installation `id`.
    pub fn silence(&self, id: u64) {
        lock(&self.silent).insert(id);
    }

    pub fn uninstall(&self, id: u64) {
        lock(&self.installations).remove(&id);
    }

    /// Every token handed out that reads a repository, oldest first: the installation and the repository.
    pub fn tokens_given(&self) -> Vec<(u64, RepoRef)> {
        lock(&self.given).clone()
    }

    /// Every token handed out that writes a repository's pull requests, oldest first.
    pub fn comment_tokens_given(&self) -> Vec<(u64, RepoRef)> {
        lock(&self.comment_tokens).clone()
    }

    /// The token the fake gives for `repo`, which a test compares with what a build carried.
    pub fn token_for(repo: &RepoRef) -> String {
        format!("ghs_fake_{}_{}", repo.owner(), repo.name())
    }

    /// The token the fake gives to write `repo`'s pull requests, which a test finds as a comment's author.
    pub fn comment_token_for(repo: &RepoRef) -> String {
        format!("ghs_fake_comments_{}_{}", repo.owner(), repo.name())
    }

    /// `Unavailable` for an installation GitHub does not answer about.
    fn answers(&self, installation: u64) -> Result<(), GitHubError> {
        if lock(&self.silent).contains(&installation) {
            return Err(GitHubError::Unavailable(format!("no answer about installation {installation}")));
        }
        Ok(())
    }

    /// Whether installation `installation` covers `repo`; `Refused` when GitHub has no such installation.
    fn covers(&self, installation: u64, repo: &RepoRef) -> Result<(), GitHubError> {
        self.answers(installation)?;
        let covered = lock(&self.installations)
            .get(&installation)
            .ok_or_else(|| unknown(installation))?
            .1
            .iter()
            .any(|r| r.repo == *repo);
        if covered {
            Ok(())
        } else {
            Err(GitHubError::Refused(format!("installation {installation} does not cover {repo}")))
        }
    }
}

fn unknown(id: u64) -> GitHubError {
    GitHubError::Refused(format!("GitHub has no installation {id} of the App"))
}

impl GitHubApp for FakeGitHubApp {
    fn install_url(&self) -> String {
        "https://github.test/apps/weft-test/installations/new".to_owned()
    }

    async fn account(&self, installation: u64) -> Result<InstallationAccount, GitHubError> {
        lock(&self.installations)
            .get(&installation)
            .map(|(account, _)| account.clone())
            .ok_or_else(|| unknown(installation))
    }

    async fn repositories(&self, installation: u64) -> Result<Vec<InstalledRepo>, GitHubError> {
        self.answers(installation)?;
        let mut repos = lock(&self.installations)
            .get(&installation)
            .map(|(_, repos)| repos.clone())
            .ok_or_else(|| unknown(installation))?;
        let named = lock(&self.default_branches);
        for found in &mut repos {
            let branch = named.get(&found.repo.to_string()).map_or("main", String::as_str);
            found.default_branch = Some(branch.to_owned());
        }
        Ok(repos)
    }

    async fn repo_token(&self, installation: u64, repo: &RepoRef) -> Result<RepoToken, GitHubError> {
        self.covers(installation, repo)?;
        lock(&self.given).push((installation, repo.clone()));
        Ok(RepoToken::new(Self::token_for(repo), EXPIRES))
    }

    async fn comment_token(&self, installation: u64, repo: &RepoRef) -> Result<RepoToken, GitHubError> {
        self.covers(installation, repo)?;
        lock(&self.comment_tokens).push((installation, repo.clone()));
        Ok(RepoToken::new(Self::comment_token_for(repo), EXPIRES))
    }

    async fn events(&self) -> Result<BTreeSet<String>, GitHubError> {
        *lock(&self.events_asked) += 1;
        match lock(&self.events_withheld).clone() {
            Some(why) => Err(why),
            None => Ok(lock(&self.events).clone()),
        }
    }
}

/// Which team each installation is linked to, in memory.
#[derive(Debug, Default)]
pub struct MemoryInstallations {
    linked: Mutex<BTreeMap<u64, Installation>>,
}

impl InstallationStore for MemoryInstallations {
    async fn link(&self, installation: &Installation) -> Result<Linked, InstallationStoreError> {
        let mut linked = lock(&self.linked);
        match linked.get(&installation.id) {
            Some(held) if held.team == installation.team => Ok(Linked::Already),
            Some(held) => Ok(Linked::ToAnotherTeam(held.team.clone())),
            None => {
                linked.insert(installation.id, installation.clone());
                Ok(Linked::Now)
            }
        }
    }

    async fn get(&self, id: u64) -> Result<Option<Installation>, InstallationStoreError> {
        Ok(lock(&self.linked).get(&id).cloned())
    }

    async fn of_team(&self, team: &TeamId) -> Result<Vec<Installation>, InstallationStoreError> {
        Ok(lock(&self.linked).values().filter(|i| i.team == *team).cloned().collect())
    }

    async fn unlink(&self, id: u64) -> Result<bool, InstallationStoreError> {
        Ok(lock(&self.linked).remove(&id).is_some())
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::github_app::AppHost;

    use super::*;

    impl AppHost for FakeGitHubApp {
        fn install(&self, id: u64, account: &str, kind: AccountKind, repos: &[(&str, bool)]) {
            FakeGitHubApp::install(self, id, account, kind, repos);
        }
        fn name_default_branch(&self, repo: &str, branch: &str) {
            FakeGitHubApp::name_default_branch(self, repo, branch);
        }
        fn subscribe(&self, events: &[&str]) {
            FakeGitHubApp::subscribe(self, events);
        }
    }

    weft_testkit::github_app_contract!((FakeGitHubApp::default(), ()));
    weft_testkit::installation_store_contract!((MemoryInstallations::default(), ()));
}
