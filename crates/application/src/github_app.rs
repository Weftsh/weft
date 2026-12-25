//! Weft's GitHub App, as a team uses it (decision 0045): linking an installation to the team of the person who
//! installed it, listing what the team's installations cover, the token a build of a private repository is
//! cloned with, and the one its pull requests are commented with.

use weft_domain::{GitHubUser, Installation, LinkRefused, RepoRef, RepoToken, TeamId, may_link};
use weft_ports::{GitHubApp, GitHubError, InstallationStore, InstallationStoreError, InstalledRepo, Linked};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Refused(LinkRefused),
    #[error("GitHub could not say: {0}")]
    GitHub(#[from] GitHubError),
    #[error(transparent)]
    Store(#[from] InstallationStoreError),
}

/// What a team's installations cover, with where to install the App on more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRepositories {
    pub install_url: String,
    /// Every repository, by full name, once.
    pub repositories: Vec<InstalledRepo>,
}

#[derive(Debug)]
pub struct GitHubApps<'a, A, I> {
    pub app: &'a A,
    pub installations: &'a I,
}

impl<A: GitHubApp, I: InstallationStore> GitHubApps<'_, A, I> {
    /// Links installation `id` to `team`, the team of `user`, who signed in with GitHub just now: only if it is
    /// on their own account or an organisation they are an admin of, and no other team holds it.
    pub async fn link(&self, user: &GitHubUser, team: &TeamId, id: u64) -> Result<Linked, AppError> {
        let account = self.app.account(id).await?;
        may_link(user, &account).map_err(AppError::Refused)?;
        let installation =
            Installation { id, account: account.login.clone(), kind: account.kind, team: team.clone() };
        match self.installations.link(&installation).await? {
            Linked::ToAnotherTeam(_) => {
                Err(AppError::Refused(LinkRefused::TakenByAnotherTeam { account: account.login }))
            }
            linked => Ok(linked),
        }
    }

    /// The repositories `team`'s installations cover. An installation GitHub no longer knows is left out.
    pub async fn repositories(&self, team: &TeamId) -> Result<AppRepositories, AppError> {
        let mut repositories = Vec::new();
        for installation in self.installations.of_team(team).await? {
            match self.app.repositories(installation.id).await {
                Ok(covered) => repositories.extend(covered),
                // Uninstalled on GitHub while its webhook was missed: it covers nothing.
                Err(GitHubError::Refused(_)) => {}
                Err(error) => return Err(error.into()),
            }
        }
        repositories.sort_by_key(|r| r.repo.to_string().to_ascii_lowercase());
        repositories.dedup_by_key(|r| r.repo.to_string().to_ascii_lowercase());
        Ok(AppRepositories { install_url: self.app.install_url(), repositories })
    }

    /// The token a build of `repo` for `team` is cloned with: from the team's own installation on the
    /// repository's account, for that repository alone. `Ok(None)` when the team has no such installation, and
    /// `Err` with why when GitHub would not give one: either way the build clones as anyone would.
    pub async fn token_for(&self, team: &TeamId, repo: &RepoRef) -> Result<Option<RepoToken>, AppError> {
        self.first_of(team, repo, |id| async move { self.app.repo_token(id, repo).await.map(Some) }).await
    }

    /// The token `team`'s pull requests on `repo` are commented with (decision 0092): from the team's own
    /// installation on the repository's account, writing that repository's pull requests alone. `Ok(None)` when the
    /// team has no such installation, and `Err` with why when GitHub would not give one.
    pub async fn comment_token_for(
        &self,
        team: &TeamId,
        repo: &RepoRef,
    ) -> Result<Option<RepoToken>, AppError> {
        self.first_of(team, repo, |id| async move { self.app.comment_token(id, repo).await.map(Some) }).await
    }

    /// `repo`'s default branch, as GitHub names it, when one of `team`'s own installations covers the repository
    /// (decision 0065): what a project made from it deploys to production unless it names another. `Ok(None)`
    /// when no installation of the team covers it, or GitHub names a branch git would not take.
    pub async fn default_branch(&self, team: &TeamId, repo: &RepoRef) -> Result<Option<String>, AppError> {
        let named = self
            .first_of(team, repo, |id| async move {
                let covered = self.app.repositories(id).await?;
                Ok(covered.into_iter().find(|r| r.repo == *repo).and_then(|r| r.default_branch))
            })
            .await?;
        Ok(named.filter(|branch| weft_domain::check_branch(branch).is_ok()))
    }

    /// The first thing `ask` finds at `team`'s own installations on `repo`'s account, newest first: an account has
    /// one installation at a time on GitHub, and an older one is still linked here when the webhook that said it was
    /// uninstalled was missed. When none has it, the newest one's answer stands. GitHub not answering ends it at once.
    async fn first_of<T, F: Future<Output = Result<Option<T>, GitHubError>>>(
        &self,
        team: &TeamId,
        repo: &RepoRef,
        ask: impl Fn(u64) -> F,
    ) -> Result<Option<T>, AppError> {
        let mut own = self.installations.of_team(team).await?;
        own.retain(|i| i.owns(repo));
        own.sort_by_key(|i| std::cmp::Reverse(i.id));
        let mut newest = None;
        for installation in own {
            match ask(installation.id).await {
                Ok(None) | Err(GitHubError::Refused(_)) if newest.is_some() => {}
                found @ (Ok(Some(_)) | Err(GitHubError::Unavailable(_))) => return Ok(found?),
                nothing => newest = Some(nothing),
            }
        }
        Ok(newest.unwrap_or(Ok(None))?)
    }

    /// The team whose installation `id` is, if one linked it.
    pub async fn team_of(&self, id: u64) -> Result<Option<TeamId>, AppError> {
        Ok(self.installations.get(id).await?.map(|i| i.team))
    }

    /// Forgets installation `id`, uninstalled on GitHub; says whether a team had it.
    pub async fn uninstalled(&self, id: u64) -> Result<bool, AppError> {
        Ok(self.installations.unlink(id).await?)
    }
}

#[cfg(test)]
#[path = "github_app_tests.rs"]
mod tests;
