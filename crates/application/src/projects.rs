//! Creating and reading projects.

use weft_domain::{
    DEFAULT_PRODUCTION_BRANCH, NameError, Project, ProjectId, ProjectSlug, RepoError, RepoRef, RootDirectory,
    RootDirectoryError, TeamId,
};
use weft_ports::{Clock, Ids, ProjectStore, ProjectStoreError};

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
    #[error("{0}")]
    InvalidFreeze(#[from] weft_domain::FreezeAfterError),
    #[error("{0}")]
    InvalidRange(#[from] weft_domain::IpNetError),
    #[error("{0}")]
    Firewall(#[from] weft_domain::FirewallError),
    #[error("{0} is taken: a project's name is its address on the platform, so pick another")]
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
            firewall: weft_domain::Firewall::default(),
            production_branch,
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

    /// The project at a name, whichever team's it is: a preview's address names the project, not its team.
    pub async fn at_name(&self, name: &str) -> Result<Option<Project>, ProjectError> {
        let Ok(slug) = ProjectSlug::parse(name) else { return Ok(None) };
        Ok(self.store.named(&slug).await?)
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

    /// Changes who may open the project (decision 0019): `change` gets its policy, and what it leaves is kept.
    pub async fn change_access(
        &self,
        team: &TeamId,
        name: &str,
        change: impl FnOnce(&mut weft_domain::AccessPolicy),
    ) -> Result<Project, ProjectError> {
        let mut project = self.get(team, name).await?;
        change(&mut project.access);
        if !self.store.set_access(&project.id, &project.access).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        Ok(project)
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
        let mut project = self.get(team, name).await?;
        project.freeze.previews = previews.unwrap_or(project.freeze.previews);
        project.freeze.production = production.unwrap_or(project.freeze.production);
        if !self.store.set_freeze(&project.id, project.freeze).await? {
            return Err(ProjectError::NotFound(name.to_owned()));
        }
        Ok(project)
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::{ManualClock, MemoryProjects, SequentialIds};
    use weft_testkit::block_on;

    use super::*;

    struct World {
        store: MemoryProjects,
        ids: SequentialIds,
        clock: ManualClock,
    }

    impl World {
        fn new() -> Self {
            Self {
                store: MemoryProjects::default(),
                ids: SequentialIds::default(),
                clock: ManualClock::at(7),
            }
        }

        fn projects(&self) -> Projects<'_, MemoryProjects, SequentialIds, ManualClock> {
            Projects { store: &self.store, ids: &self.ids, clock: &self.clock }
        }
    }

    fn team() -> TeamId {
        TeamId::parse("team_a").unwrap()
    }

    fn new(name: &str, repo: &str) -> NewProject {
        NewProject {
            name: name.to_owned(),
            repo: repo.to_owned(),
            root_directory: None,
            production_branch: None,
        }
    }

    #[test]
    fn creates_a_project_from_a_name_and_a_repository() {
        let world = World::new();
        let project = block_on(world.projects().create(&team(), &new("shop", "Acme/Shop"))).unwrap();
        assert_eq!(project.id.as_str(), "prj_1");
        assert_eq!(project.repo.to_string(), "acme/shop");
        assert_eq!(project.created_at.as_millis(), 7);
        assert_eq!(block_on(world.projects().get(&team(), "shop")), Ok(project));
    }

    #[test]
    fn deploys_main_to_production_unless_the_project_names_another_branch() {
        let world = World::new();
        let shop = block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
        assert_eq!(shop.production_branch, "main");
        let named = NewProject { production_branch: Some(" master ".to_owned()), ..new("blog", "acme/blog") };
        let blog = block_on(world.projects().create(&team(), &named)).unwrap();
        assert_eq!(blog.production_branch, "master");
        let moved =
            block_on(world.projects().set_production_branch(&team(), "blog", "release/2026")).unwrap();
        assert_eq!(moved.production_branch, "release/2026");
        assert_eq!(
            block_on(world.projects().get(&team(), "blog")).unwrap().production_branch,
            "release/2026"
        );
    }

    #[test]
    fn refuses_a_production_branch_git_could_take_for_an_option() {
        let world = World::new();
        let named =
            NewProject { production_branch: Some("--upload-pack=x".to_owned()), ..new("shop", "acme/shop") };
        let refused = block_on(world.projects().create(&team(), &named));
        assert!(matches!(refused, Err(ProjectError::InvalidBranch(_))), "{refused:?}");
        block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
        let refused = block_on(world.projects().set_production_branch(&team(), "shop", "a..b"));
        assert!(matches!(refused, Err(ProjectError::InvalidBranch(_))), "{refused:?}");
        assert_eq!(block_on(world.projects().get(&team(), "shop")).unwrap().production_branch, "main");
    }

    #[test]
    fn refuses_a_name_the_team_already_uses() {
        let world = World::new();
        block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
        let again = block_on(world.projects().create(&team(), &new("shop", "acme/other")));
        assert_eq!(again, Err(ProjectError::NameTaken(ProjectSlug::parse("shop").unwrap())));
    }

    #[test]
    fn explains_a_bad_name_or_repository() {
        let world = World::new();
        let bad_name = block_on(world.projects().create(&team(), &new("My Shop", "acme/shop")));
        assert_eq!(bad_name, Err(ProjectError::InvalidName(NameError::InvalidCharacter)));
        let bad_repo = block_on(world.projects().create(&team(), &new("shop", "shop")));
        assert_eq!(bad_repo, Err(ProjectError::InvalidRepo(RepoError::Shape)));
    }

    #[test]
    fn says_when_a_project_does_not_exist() {
        let world = World::new();
        assert_eq!(
            block_on(world.projects().get(&team(), "nope")),
            Err(ProjectError::NotFound("nope".to_owned()))
        );
        assert_eq!(
            block_on(world.projects().get(&team(), "Not A Slug")),
            Err(ProjectError::NotFound("Not A Slug".to_owned()))
        );
    }

    #[test]
    fn keeps_where_in_the_repository_the_project_lives() {
        let world = World::new();
        let mut site = new("site", "acme/monorepo");
        site.root_directory = Some("web/site/".to_owned());
        let created = block_on(world.projects().create(&team(), &site)).unwrap();
        assert_eq!(created.root.map(|r| r.to_string()).as_deref(), Some("web/site"));
        let moved = block_on(world.projects().set_root(&team(), "site", "apps/web")).unwrap();
        assert_eq!(moved.root.map(|r| r.to_string()).as_deref(), Some("apps/web"));
        let cleared = block_on(world.projects().set_root(&team(), "site", "")).unwrap();
        assert_eq!(cleared.root, None);
        assert_eq!(block_on(world.projects().get(&team(), "site")).unwrap().root, None);
    }

    #[test]
    fn refuses_a_root_directory_outside_the_repository() {
        let world = World::new();
        let mut site = new("site", "acme/monorepo");
        site.root_directory = Some("../elsewhere".to_owned());
        assert!(matches!(
            block_on(world.projects().create(&team(), &site)),
            Err(ProjectError::InvalidRoot(_))
        ));
        block_on(world.projects().create(&team(), &new("site", "acme/monorepo"))).unwrap();
        let moved = block_on(world.projects().set_root(&team(), "site", "/etc"));
        assert!(matches!(moved, Err(ProjectError::InvalidRoot(_))));
        assert!(matches!(
            block_on(world.projects().set_root(&team(), "nothing", "web")),
            Err(ProjectError::NotFound(_))
        ));
    }

    #[test]
    fn changes_when_one_environment_freezes_and_keeps_the_other() {
        use weft_domain::{FreezeAfter, FreezePolicy};
        let world = World::new();
        block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
        let on = block_on(world.projects().set_freeze(&team(), "shop", None, Some("30"))).unwrap();
        assert_eq!(
            on.freeze,
            FreezePolicy { previews: FreezeAfter::Default, production: FreezeAfter::Minutes(30) }
        );
        let both = block_on(world.projects().set_freeze(&team(), "shop", Some("never"), None)).unwrap();
        assert_eq!(
            both.freeze,
            FreezePolicy { previews: FreezeAfter::Never, production: FreezeAfter::Minutes(30) }
        );
        assert_eq!(block_on(world.projects().get(&team(), "shop")).unwrap().freeze, both.freeze);
    }

    #[test]
    fn refuses_a_freeze_it_cannot_read_and_changes_nothing() {
        let world = World::new();
        block_on(world.projects().create(&team(), &new("shop", "acme/shop"))).unwrap();
        let refused = block_on(world.projects().set_freeze(&team(), "shop", Some("5"), Some("soon")));
        assert!(matches!(refused, Err(ProjectError::InvalidFreeze(_))), "{refused:?}");
        let kept = block_on(world.projects().get(&team(), "shop")).unwrap();
        assert_eq!(kept.freeze, weft_domain::FreezePolicy::default(), "not even the previews' half");
        let missing = block_on(world.projects().set_freeze(&team(), "nope", Some("5"), None));
        assert_eq!(missing, Err(ProjectError::NotFound("nope".to_owned())));
    }
}
