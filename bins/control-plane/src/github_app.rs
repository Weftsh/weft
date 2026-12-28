//! Weft's GitHub App as the control plane holds it (decision 0045): whichever adapter and store it was given,
//! behind object-safe traits, so `AppState` needs no type parameter for them, and handed to the use cases as
//! ports again.

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use weft_adapter_postgres::without_a_place;
use weft_application::{AppError, GitHubApps};
use weft_domain::{Installation, InstallationAccount, RepoRef, RepoToken, TeamId};
use weft_ports::{GitHubApp, GitHubError, InstallationStore, InstallationStoreError, InstalledRepo, Linked};

use crate::state::{AppState, Stores};

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub(crate) trait AppOnGitHub: Send + Sync {
    fn install_url(&self) -> String;
    fn account(&self, id: u64) -> Boxed<'_, Result<InstallationAccount, GitHubError>>;
    fn repositories(&self, id: u64) -> Boxed<'_, Result<Vec<InstalledRepo>, GitHubError>>;
    /// The repository is owned so the future borrows only the App: a future borrowing two things has no one
    /// lifetime the port's can be.
    fn repo_token(&self, id: u64, repo: RepoRef) -> Boxed<'_, Result<RepoToken, GitHubError>>;
    fn comment_token(&self, id: u64, repo: RepoRef) -> Boxed<'_, Result<RepoToken, GitHubError>>;
    fn events(&self) -> Boxed<'_, Result<BTreeSet<String>, GitHubError>>;
}

impl<T: GitHubApp> AppOnGitHub for T {
    fn install_url(&self) -> String {
        GitHubApp::install_url(self)
    }
    fn account(&self, id: u64) -> Boxed<'_, Result<InstallationAccount, GitHubError>> {
        Box::pin(GitHubApp::account(self, id))
    }
    fn repositories(&self, id: u64) -> Boxed<'_, Result<Vec<InstalledRepo>, GitHubError>> {
        Box::pin(GitHubApp::repositories(self, id))
    }
    fn repo_token(&self, id: u64, repo: RepoRef) -> Boxed<'_, Result<RepoToken, GitHubError>> {
        Box::pin(async move { GitHubApp::repo_token(self, id, &repo).await })
    }
    fn comment_token(&self, id: u64, repo: RepoRef) -> Boxed<'_, Result<RepoToken, GitHubError>> {
        Box::pin(async move { GitHubApp::comment_token(self, id, &repo).await })
    }
    fn events(&self) -> Boxed<'_, Result<BTreeSet<String>, GitHubError>> {
        Box::pin(GitHubApp::events(self))
    }
}

pub(crate) trait LinkedInstallations: Send + Sync {
    fn link(&self, installation: Installation) -> Boxed<'_, Result<Linked, InstallationStoreError>>;
    fn get(&self, id: u64) -> Boxed<'_, Result<Option<Installation>, InstallationStoreError>>;
    fn of_team(&self, team: TeamId) -> Boxed<'_, Result<Vec<Installation>, InstallationStoreError>>;
    fn unlink(&self, id: u64) -> Boxed<'_, Result<bool, InstallationStoreError>>;
}

impl<T: InstallationStore> LinkedInstallations for T {
    fn link(&self, installation: Installation) -> Boxed<'_, Result<Linked, InstallationStoreError>> {
        Box::pin(async move { InstallationStore::link(self, &installation).await })
    }
    fn get(&self, id: u64) -> Boxed<'_, Result<Option<Installation>, InstallationStoreError>> {
        Box::pin(InstallationStore::get(self, id))
    }
    fn of_team(&self, team: TeamId) -> Boxed<'_, Result<Vec<Installation>, InstallationStoreError>> {
        Box::pin(async move { InstallationStore::of_team(self, &team).await })
    }
    fn unlink(&self, id: u64) -> Boxed<'_, Result<bool, InstallationStoreError>> {
        Box::pin(InstallationStore::unlink(self, id))
    }
}

/// The App, as a port again.
#[derive(Clone)]
pub(crate) struct DynApp(Arc<dyn AppOnGitHub>);

impl GitHubApp for DynApp {
    fn install_url(&self) -> String {
        self.0.install_url()
    }
    fn account(&self, id: u64) -> impl Future<Output = Result<InstallationAccount, GitHubError>> + Send {
        self.0.account(id)
    }
    fn repositories(&self, id: u64) -> impl Future<Output = Result<Vec<InstalledRepo>, GitHubError>> + Send {
        self.0.repositories(id)
    }
    fn repo_token(
        &self,
        id: u64,
        repo: &RepoRef,
    ) -> impl Future<Output = Result<RepoToken, GitHubError>> + Send {
        // A claim asks for it as it hands out a build, and GitHub may take long.
        without_a_place(self.0.repo_token(id, repo.clone()))
    }
    fn comment_token(
        &self,
        id: u64,
        repo: &RepoRef,
    ) -> impl Future<Output = Result<RepoToken, GitHubError>> + Send {
        self.0.comment_token(id, repo.clone())
    }
    fn events(&self) -> impl Future<Output = Result<BTreeSet<String>, GitHubError>> + Send {
        self.0.events()
    }
}

/// The store of which team each installation is, as a port again.
#[derive(Clone)]
pub(crate) struct DynInstallations(Arc<dyn LinkedInstallations>);

impl InstallationStore for DynInstallations {
    fn link(
        &self,
        installation: &Installation,
    ) -> impl Future<Output = Result<Linked, InstallationStoreError>> + Send {
        self.0.link(installation.clone())
    }
    fn get(
        &self,
        id: u64,
    ) -> impl Future<Output = Result<Option<Installation>, InstallationStoreError>> + Send {
        self.0.get(id)
    }
    fn of_team(
        &self,
        team: &TeamId,
    ) -> impl Future<Output = Result<Vec<Installation>, InstallationStoreError>> + Send {
        self.0.of_team(team.clone())
    }
    fn unlink(&self, id: u64) -> impl Future<Output = Result<bool, InstallationStoreError>> + Send {
        self.0.unlink(id)
    }
}

/// The App and which team each of its installations is.
#[derive(Clone)]
pub(crate) struct WeftApp {
    app: DynApp,
    installations: DynInstallations,
}

/// Why the App got no token from GitHub, for a log: GitHub's own words when it refused.
pub(crate) fn why_no_token(error: &AppError) -> String {
    match error {
        AppError::GitHub(GitHubError::Refused(why)) => format!("GitHub said: {why}"),
        other => other.to_string(),
    }
}

impl WeftApp {
    pub(crate) fn apps(&self) -> GitHubApps<'_, DynApp, DynInstallations> {
        GitHubApps { app: &self.app, installations: &self.installations }
    }

    /// The events the App is subscribed to in its settings on GitHub.
    pub(crate) async fn events(&self) -> Result<BTreeSet<String>, GitHubError> {
        GitHubApp::events(&self.app).await
    }
}

impl<S: Stores> AppState<S> {
    /// Clones teams' private repositories through Weft's GitHub App (decision 0045), keeping which team each of
    /// its installations is in `installations`.
    #[must_use]
    pub fn with_github_app(
        mut self,
        app: impl GitHubApp + 'static,
        installations: impl InstallationStore + 'static,
    ) -> Self {
        self.weft_app = Some(WeftApp {
            app: DynApp(Arc::new(app)),
            installations: DynInstallations(Arc::new(installations)),
        });
        self
    }
}
