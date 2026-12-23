//! Weft's GitHub App (decision 0045): what an installation is on, the repositories it covers and a token for one
//! of them (`GitHubApp`), and which team each installation is linked to (`InstallationStore`).

use std::collections::BTreeSet;
use std::future::Future;

use weft_domain::{Installation, InstallationAccount, RepoRef, RepoToken, TeamId};

use crate::GitHubError;

/// A repository an installation covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRepo {
    pub repo: RepoRef,
    pub private: bool,
    /// The branch GitHub names the repository's default, as it says; absent when it does not say.
    pub default_branch: Option<String>,
}

/// The App, as its operator registered it on GitHub.
///
/// - `install_url` is where a person installs it on an account and chooses repositories.
/// - `account` says which account an installation is on; an installation GitHub does not know is `Refused`.
/// - `repositories` lists what an installation covers, by full name, each with its default branch.
/// - `repo_token` gives a token that reads one repository's contents and nothing else, for about an hour. A
///   repository the installation does not cover is `Refused`: GitHub never widens a token to fit.
/// - `comment_token` gives a token that writes one repository's pull requests (their comments) and nothing else,
///   for about an hour, refused alike (decision 0092).
/// - `events` says which events the App is subscribed to, by GitHub's names for them, exactly as its settings have
///   them. An answer that does not say is an error, never none.
pub trait GitHubApp: Send + Sync {
    fn install_url(&self) -> String;

    fn account(
        &self,
        installation: u64,
    ) -> impl Future<Output = Result<InstallationAccount, GitHubError>> + Send;

    fn repositories(
        &self,
        installation: u64,
    ) -> impl Future<Output = Result<Vec<InstalledRepo>, GitHubError>> + Send;

    fn repo_token(
        &self,
        installation: u64,
        repo: &RepoRef,
    ) -> impl Future<Output = Result<RepoToken, GitHubError>> + Send;

    fn comment_token(
        &self,
        installation: u64,
        repo: &RepoRef,
    ) -> impl Future<Output = Result<RepoToken, GitHubError>> + Send;

    fn events(&self) -> impl Future<Output = Result<BTreeSet<String>, GitHubError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallationStoreError {
    #[error("GitHub App installations are unavailable: {0}")]
    Unavailable(String),
}

/// What linking an installation did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Linked {
    Now,
    /// It was this team's already.
    Already,
    /// Another team holds it, and keeps it.
    ToAnotherTeam(TeamId),
}

/// Which team each installation belongs to.
///
/// - `link` links an installation to its team unless another team holds it; one team's link never moves to
///   another, however many try at once.
/// - `of_team` lists a team's installations; `unlink` says whether there was one to remove.
pub trait InstallationStore: Send + Sync {
    fn link(
        &self,
        installation: &Installation,
    ) -> impl Future<Output = Result<Linked, InstallationStoreError>> + Send;

    fn get(
        &self,
        id: u64,
    ) -> impl Future<Output = Result<Option<Installation>, InstallationStoreError>> + Send;

    fn of_team(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<Installation>, InstallationStoreError>> + Send;

    fn unlink(&self, id: u64) -> impl Future<Output = Result<bool, InstallationStoreError>> + Send;
}

/// A shared App: what the control plane and a test can both hold.
impl<T: GitHubApp + ?Sized> GitHubApp for std::sync::Arc<T> {
    fn install_url(&self) -> String {
        (**self).install_url()
    }

    fn account(
        &self,
        installation: u64,
    ) -> impl Future<Output = Result<InstallationAccount, GitHubError>> + Send {
        (**self).account(installation)
    }

    fn repositories(
        &self,
        installation: u64,
    ) -> impl Future<Output = Result<Vec<InstalledRepo>, GitHubError>> + Send {
        (**self).repositories(installation)
    }

    fn repo_token(
        &self,
        installation: u64,
        repo: &RepoRef,
    ) -> impl Future<Output = Result<RepoToken, GitHubError>> + Send {
        (**self).repo_token(installation, repo)
    }

    fn comment_token(
        &self,
        installation: u64,
        repo: &RepoRef,
    ) -> impl Future<Output = Result<RepoToken, GitHubError>> + Send {
        (**self).comment_token(installation, repo)
    }

    fn events(&self) -> impl Future<Output = Result<BTreeSet<String>, GitHubError>> + Send {
        (**self).events()
    }
}
