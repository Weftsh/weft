//! Where projects are kept: Postgres in production, memory in tests.

use std::future::Future;

use weft_domain::{
    AccessPolicy, DeployPaths, Firewall, FirewallChange, FirewallError, FreezePolicy, MemoryFigures, Project,
    ProjectBuild, ProjectId, ProjectSlug, RepoRef, RevisionId, RootDirectory, ServerId, TeamId,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectStoreError {
    #[error("{0} is taken in this team: choose another name")]
    NameTaken(ProjectSlug),
    #[error("the project store is unavailable: {0}")]
    Unavailable(String),
}

/// What one change to a project's firewall came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirewallChanged {
    /// No project has that id.
    NoProject,
    /// The firewall it held refused the change (a hundred rules already), and it is as it was.
    Refused(FirewallError),
    /// The firewall as it is now, and whether the change made a difference.
    Made { firewall: Firewall, changed: bool },
}

/// What a project's people set and change a part at a time: each change is made to what stands, never written over it
/// from an earlier look. Two people removed at once were once both told so, and one kept their access.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Who may open its previews, and its production when protected.
    pub access: AccessPolicy,
    /// When its previews and its production freeze once idle.
    pub freeze: FreezePolicy,
    /// How much memory its production and its previews get (decision 0257).
    pub memory: MemoryFigures,
    /// Its own build settings (decision 0098).
    pub build: ProjectBuild,
}

impl Settings {
    pub fn of(project: &Project) -> Self {
        Self {
            access: project.access.clone(),
            freeze: project.freeze,
            memory: project.memory,
            build: project.build.clone(),
        }
    }

    /// Puts them in place of `project`'s.
    pub fn set(self, project: &mut Project) {
        (project.access, project.freeze) = (self.access, self.freeze);
        (project.memory, project.build) = (self.memory, self.build);
    }
}

/// Projects, unique by name inside a team. Free hosts are `<project>-<scope>.<platform>` (decision 0195), so
/// two teams may both have `shop`.
///
/// - `create` refuses a project with a name the same team already has, atomically: two creates racing for one
///   name in one team leave exactly one project.
/// - `find` finds a team's project by name; another team's is never found.
/// - `by_scope` finds the project whose free-host scope is `scope`, whatever its team, without reading the others: a
///   page anyone may open asks by it. No name alone finds a project: two teams may both have it.
/// - `by_id` finds a project by id whatever its team, for what knows only its id (a custom domain, a build).
/// - `with_repo` lists every team's projects that deploy a repository, by name.
/// - `list` returns a team's projects sorted by name; `all` every team's, by name, for what serves them all
///   (Weft's names in DNS).
/// - `set_root` changes a project's root directory (`None`: the repository's root), and says whether the
///   project exists.
/// - `change_settings` hands `change` the settings as they stand, keeps what it makes of them when it says so (`true`), and
///   answers with the project as it is then, in one step: of two changes at once, the second is made to what the first
///   left. Nothing for a project it does not have, and `change` is not called.
/// - `set_imported_from` keeps the id of the Vercel project it was imported from, which a `vercel.json` in its
///   repository may name it by (decision 0167), in place of any it had, and says whether the project exists.
/// - `change_firewall` makes one change to the firewall the store holds for the project, in one step: two
///   changes at once both take effect, and neither takes it past its hundred rules (decision 0056).
/// - `start`, `starts_with`, `started_by` and `ended_on` change the stop of a project that is stopped, each in one step
///   that looks at the stop as it stands. Each says whether it changed anything, so never for a project that is not
///   stopped, or that it does not have. How many stops there were is kept through a start.
pub trait ProjectStore: Send + Sync {
    fn create(&self, project: Project) -> impl Future<Output = Result<(), ProjectStoreError>> + Send;

    fn find(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> impl Future<Output = Result<Option<Project>, ProjectStoreError>> + Send;

    /// The project whose free-host scope is `scope` (decision 0195).
    fn by_scope(
        &self,
        scope: &str,
    ) -> impl Future<Output = Result<Option<Project>, ProjectStoreError>> + Send;

    fn by_id(
        &self,
        id: &ProjectId,
    ) -> impl Future<Output = Result<Option<Project>, ProjectStoreError>> + Send;

    fn with_repo(
        &self,
        repo: &RepoRef,
    ) -> impl Future<Output = Result<Vec<Project>, ProjectStoreError>> + Send;

    fn list(&self, team: &TeamId) -> impl Future<Output = Result<Vec<Project>, ProjectStoreError>> + Send;

    fn all(&self) -> impl Future<Output = Result<Vec<Project>, ProjectStoreError>> + Send;

    fn set_root(
        &self,
        project: &ProjectId,
        root: Option<&RootDirectory>,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Names the branch whose deploys go to production (decision 0065); false for a project it does not have.
    fn set_production_branch(
        &self,
        project: &ProjectId,
        branch: &str,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Whether non-production branch pushes create preview deployments; false for a project it does not have.
    fn set_branch_previews_enabled(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Whether GitHub pushes create deployments (decision 0203); false for a project it does not have.
    fn set_auto_deploy(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// The files and folders a push has to change to deploy it, in place of those it had (decision 2505); false for a
    /// project it does not have.
    fn set_deploy_paths(
        &self,
        project: &ProjectId,
        paths: &DeployPaths,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Whether a Dockerfile deploy runs as a worker only (decision 0206); false for a project it does not have.
    fn set_worker_only(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Whether production down/up is mailed (decision 0197); false for a project it does not have.
    fn set_uptime_alerts_enabled(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Whether recovery mails are sent after a mailed down; false for a project it does not have.
    fn set_uptime_recovery_alerts(
        &self,
        project: &ProjectId,
        enabled: bool,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Per-project downtime delay override in seconds, or `None` to inherit the team; false if missing.
    fn set_downtime_alert_delay_seconds(
        &self,
        project: &ProjectId,
        seconds: Option<u32>,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Per-project deploy-pause override, or `None` to inherit the team; false if missing.
    fn set_pause_alerts_during_deploy(
        &self,
        project: &ProjectId,
        pause: Option<bool>,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    fn change_settings(
        &self,
        project: &ProjectId,
        change: &mut (dyn FnMut(&mut Settings) -> bool + Send),
    ) -> impl Future<Output = Result<Option<Project>, ProjectStoreError>> + Send;

    fn set_imported_from(
        &self,
        project: &ProjectId,
        vercel: &str,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    fn change_firewall(
        &self,
        project: &ProjectId,
        change: FirewallChange,
    ) -> impl Future<Output = Result<FirewallChanged, ProjectStoreError>> + Send;

    /// The project is not stopped any more.
    fn start(&self, project: &ProjectId) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// `revision` is the deploy that starts the project, asked for as the stop `number` stood with `over` noted. False,
    /// and nothing changes, where the project runs, another stop stands, another deploy than `over` is noted by now, or
    /// `revision` is noted already. Which of two deploys is the newer is for the caller to say, who read `over`.
    fn starts_with(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        number: u64,
        over: Option<&RevisionId>,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// The project is not stopped any more, if `revision` is the deploy that starts it.
    fn started_by(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    /// Nothing of the project runs on `server` any more, said of the stop `number`: another stop still waits for it.
    fn ended_on(
        &self,
        project: &ProjectId,
        server: &ServerId,
        number: u64,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;
}
