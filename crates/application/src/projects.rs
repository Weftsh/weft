//! Creating and reading projects.

use weft_domain::{
    DEFAULT_PRODUCTION_BRANCH, NameError, Project, ProjectId, ProjectSlug, RepoError, RepoRef, RootDirectory,
    RootDirectoryError, TeamId,
};
use weft_ports::{Clock, Ids, ProjectStore, ProjectStoreError, Settings};

/// A production branch, as git's rules for a branch name allow it.
fn branch_named(branch: &str) -> Result<String, ProjectError> {
    weft_domain::check_branch(branch)?;
    Ok(branch.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectError {
    #[error("{0}")]
    InvalidName(#[from] NameError),
    #[error("{0}")]
    InvalidRepo(#[from] RepoError),
    #[error("{0}")]
    InvalidRoot(#[from] RootDirectoryError),
    #[error("{0}")]
    InvalidBranch(#[from] weft_domain::RefError),
    #[error("{0}")]
    InvalidGrantee(#[from] weft_domain::GranteeError),
    #[error(
        "this project's access policy names {} already, the most it may: take one off with `weft access deny`, or let in a \
         GitHub organisation or team, which counts as one",
        weft_domain::MAX_GRANTEES
    )]
    TooManyGrantees,
    #[error("{0}")]
    InvalidFreeze(#[from] weft_domain::FreezeAfterError),
    #[error("{0}")]
    InvalidBuild(#[from] weft_domain::ProjectBuildError),
    #[error("{0}")]
    InvalidRange(#[from] weft_domain::IpNetError),
    #[error("{0}")]
    Firewall(#[from] weft_domain::FirewallError),
    #[error("{0} is taken in this team: pick another name")]
    NameTaken(ProjectSlug),
    #[error("no project called {0}")]
    NotFound(String),
    #[error("projects are unavailable right now: {0}")]
    Unavailable(String),
}

impl From<ProjectStoreError> for ProjectError {
    fn from(error: ProjectStoreError) -> Self {
        match error {
            ProjectStoreError::NameTaken(name) => Self::NameTaken(name),
            ProjectStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// What it takes to start a project: a name, the repository it deploys, and where in it the project lives
/// (`None` or empty: the repository's root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    pub name: String,
    pub repo: String,
    pub root_directory: Option<String>,
    /// The branch whose deploys go to production; `None` or empty: `main` (decision 0065).
    pub production_branch: Option<String>,
    /// Custom relative Dockerfile path (such as `ci_cd/Dockerfile`) or `none` to skip root `Dockerfile` detection.
    pub dockerfile_path: Option<String>,
    /// Node version override (`22`, `22.x`, …) or `auto` / empty to leave auto-detect (decision 0090).
    pub node_version: Option<String>,
}

/// The ports project use cases need.
#[derive(Debug)]
pub struct Projects<'a, S, I: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<S: ProjectStore, I: Ids + ?Sized, C: Clock + ?Sized> Projects<'_, S, I, C> {
    pub async fn create(&self, team: &TeamId, new: &NewProject) -> Result<Project, ProjectError> {
        let name = ProjectSlug::parse(new.name.trim())?;
        let repo = RepoRef::parse(&new.repo)?;
        let root = RootDirectory::parse(new.root_directory.as_deref().unwrap_or_default())?;
        let production_branch = match new.production_branch.as_deref().map(str::trim) {
            Some(branch) if !branch.is_empty() => branch_named(branch)?,
            _ => DEFAULT_PRODUCTION_BRANCH.to_owned(),
        };
        let mut build = weft_domain::ProjectBuild::default();
        if let Some(dockerfile) = &new.dockerfile_path {
            build.set(weft_domain::BuildSetting::Dockerfile, dockerfile)?;
        }
        if let Some(node) = &new.node_version {
            build.set(weft_domain::BuildSetting::Node, node)?;
        }
        let id =
            ProjectId::parse(&self.ids.next("prj")).map_err(|e| ProjectError::Unavailable(e.to_string()))?;
        let project = Project {
            id,
            team: team.clone(),
            name,
            repo,
            root,
            access: weft_domain::AccessPolicy::default(),
            freeze: weft_domain::FreezePolicy::default(),
            memory: weft_domain::MemoryFigures::default(),
            firewall: weft_domain::Firewall::default(),
            production_branch,
            branch_previews_enabled: true,
            auto_deploy: true,
            deploy_paths: Default::default(),
            worker_only: false,
            uptime_alerts_enabled: true,
            uptime_recovery_alerts: true,
            downtime_alert_delay_seconds: None,
            pause_alerts_during_deploy: None,
            build,
            imported_from: None,
            stopped: None,
            stops: 0,
            created_at: self.clock.now(),
        };
        self.store.create(project.clone()).await?;
        Ok(project)
    }

    pub async fn get(&self, team: &TeamId, name: &str) -> Result<Project, ProjectError> {
        let slug = ProjectSlug::parse(name).map_err(|_| ProjectError::NotFound(name.to_owned()))?;
        self.store.find(team, &slug).await?.ok_or_else(|| ProjectError::NotFound(name.to_owned()))
    }

    pub async fn list(&self, team: &TeamId) -> Result<Vec<Project>, ProjectError> {
        Ok(self.store.list(team).await?)
    }

    /// Every team's projects of a repository, for GitHub's webhooks: a push names a repository, not a team.
    /// A repository that is not valid is nobody's.
    pub async fn of_repo(&self, repo: &str) -> Result<Vec<Project>, ProjectError> {
        let Ok(repo) = RepoRef::parse(repo) else { return Ok(Vec::new()) };
        Ok(self.store.with_repo(&repo).await?)
    }

    /// The project with an id, whichever team's it is: a custom domain and a build name only the id.
    pub async fn by_id(&self, id: &ProjectId) -> Result<Option<Project>, ProjectError> {
        Ok(self.store.by_id(id).await?)
    }

    /// The project whose free-host scope is `scope`, whichever team's it is (decision 0195).
    pub async fn at_scope(&self, scope: &str) -> Result<Option<Project>, ProjectError> {
        if !weft_domain::is_project_scope(scope) {
            return Ok(None);
        }
        Ok(self.store.by_scope(scope).await?)
    }

    /// Moves the project to another directory of its repository (empty: the root), from its next deploy.
    pub async fn set_root(&self, team: &TeamId, name: &str, root: &str) -> Result<Project, ProjectError> {
        let root = RootDirectory::parse(root)?;
        let mut project = self.get(team, name).await?;
        if !self.store.set_root(&project.id, root.as_ref()).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.root = root;
        Ok(project)
    }

    /// Names the branch whose deploys go to production, from the project's next deploy (decision 0065).
    pub async fn set_production_branch(
        &self,
        team: &TeamId,
        name: &str,
        branch: &str,
    ) -> Result<Project, ProjectError> {
        let branch = branch_named(branch.trim())?;
        let mut project = self.get(team, name).await?;
        if !self.store.set_production_branch(&project.id, &branch).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.production_branch = branch;
        Ok(project)
    }

    /// Keeps the id of the Vercel project this one was imported from, by which a `vercel.json` written for Vercel
    /// names it among its related projects (decision 0167).
    pub async fn set_imported_from(
        &self,
        team: &TeamId,
        name: &str,
        vercel: &str,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        if !self.store.set_imported_from(&project.id, vercel).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.imported_from = Some(vercel.to_owned());
        Ok(project)
    }

    /// Changes the project's own build settings (decision 0098), from its next build: each of `changes` is set, an
    /// empty value clearing it, and the others are kept. Nothing is changed when one is refused.
    pub async fn set_build(
        &self,
        team: &TeamId,
        name: &str,
        changes: &[(weft_domain::BuildSetting, &str)],
    ) -> Result<Project, ProjectError> {
        self.change(team, name, |settings| {
            for (setting, value) in changes {
                settings.build.set(*setting, value)?;
            }
            Ok(())
        })
        .await
    }

    /// Changes who may open the project (decision 0019): `change` gets its policy, and what it leaves is kept. Nobody is
    /// added past `MAX_GRANTEES`, and a policy that names more already keeps them.
    pub async fn change_access(
        &self,
        team: &TeamId,
        name: &str,
        change: impl FnOnce(&mut weft_domain::AccessPolicy) + Send,
    ) -> Result<Project, ProjectError> {
        self.change(team, name, |settings| {
            let named = settings.access.grantees().len();
            change(&mut settings.access);
            if settings.access.grantees().len() > named.max(weft_domain::MAX_GRANTEES) {
                return Err(ProjectError::TooManyGrantees);
            }
            Ok(())
        })
        .await
    }

    /// Makes one change to what the store holds of the project's settings; one it refuses changes nothing.
    pub(crate) async fn change(
        &self,
        team: &TeamId,
        name: &str,
        change: impl FnOnce(&mut Settings) -> Result<(), ProjectError> + Send,
    ) -> Result<Project, ProjectError> {
        let project = self.get(team, name).await?;
        let (mut change, mut made) = (Some(change), Ok(()));
        let mut once = |settings: &mut Settings| {
            made = change.take().map_or(Ok(()), |change| change(settings));
            made.is_ok()
        };
        let changed = self.store.change_settings(&project.id, &mut once).await?;
        made?;
        changed.ok_or_else(|| ProjectError::NotFound(name.to_owned()))
    }

    /// Changes when the project's previews and production freeze (decision 0051): each given as idle minutes,
    /// `never` or `default`, and each left out kept. Nothing changes unless both read.
    pub async fn set_freeze(
        &self,
        team: &TeamId,
        name: &str,
        previews: Option<&str>,
        production: Option<&str>,
    ) -> Result<Project, ProjectError> {
        let previews = previews.map(weft_domain::FreezeAfter::parse).transpose()?;
        let production = production.map(weft_domain::FreezeAfter::parse).transpose()?;
        self.change(team, name, |settings| {
            settings.freeze.previews = previews.unwrap_or(settings.freeze.previews);
            settings.freeze.production = production.unwrap_or(settings.freeze.production);
            Ok(())
        })
        .await
    }

    /// Turns branch preview deployments on or off for pushes and pull requests to non-production branches.
    pub async fn set_branch_previews_enabled(
        &self,
        team: &TeamId,
        name: &str,
        enabled: bool,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        if !self.store.set_branch_previews_enabled(&project.id, enabled).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.branch_previews_enabled = enabled;
        Ok(project)
    }

    /// Turns automatic GitHub push deploys on or off (decision 0203). Manual deploys still build when off.
    pub async fn set_auto_deploy(
        &self,
        team: &TeamId,
        name: &str,
        enabled: bool,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        if !self.store.set_auto_deploy(&project.id, enabled).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.auto_deploy = enabled;
        Ok(project)
    }

    /// Whether a Dockerfile deploy's one process is a worker with no HTTP PORT (decision 0206).
    pub async fn set_worker_only(
        &self,
        team: &TeamId,
        name: &str,
        enabled: bool,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        if !self.store.set_worker_only(&project.id, enabled).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.worker_only = enabled;
        Ok(project)
    }

    /// Whether production down/up is mailed for this project (decision 0197).
    pub async fn set_uptime_alerts_enabled(
        &self,
        team: &TeamId,
        name: &str,
        enabled: bool,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        if !self.store.set_uptime_alerts_enabled(&project.id, enabled).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.uptime_alerts_enabled = enabled;
        Ok(project)
    }

    /// Whether recovery mails are sent after a mailed down for this project.
    pub async fn set_uptime_recovery_alerts(
        &self,
        team: &TeamId,
        name: &str,
        enabled: bool,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        if !self.store.set_uptime_recovery_alerts(&project.id, enabled).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.uptime_recovery_alerts = enabled;
        Ok(project)
    }

    /// Per-project downtime delay override, or `None` to inherit the team default.
    pub async fn set_downtime_alert_delay_seconds(
        &self,
        team: &TeamId,
        name: &str,
        seconds: Option<u32>,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        let seconds = seconds.map(|raw| {
            u32::try_from(weft_domain::clamp_downtime_delay(u64::from(raw)).as_secs()).unwrap_or(u32::MAX)
        });
        if !self.store.set_downtime_alert_delay_seconds(&project.id, seconds).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.downtime_alert_delay_seconds = seconds;
        Ok(project)
    }

    /// Per-project deploy-pause override, or `None` to inherit the team default.
    pub async fn set_pause_alerts_during_deploy(
        &self,
        team: &TeamId,
        name: &str,
        pause: Option<bool>,
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        if !self.store.set_pause_alerts_during_deploy(&project.id, pause).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        project.pause_alerts_during_deploy = pause;
        Ok(project)
    }
}

#[cfg(test)]
#[path = "projects_tests.rs"]
mod tests;
