//! A project: one GitHub repo deployed as one app. The only noun most people ever need.

use std::fmt;

use crate::ids::{ProjectId, TeamId};
use crate::names::ProjectSlug;
use crate::time::Timestamp;

#[path = "deploy_paths.rs"]
mod deploy_paths;
#[path = "project_stop.rs"]
mod project_stop;
pub use deploy_paths::{DeployPaths, DeployPathsError, MOST_DEPLOY_PATHS};
pub use project_stop::{PassedByStop, Stop, Stopping};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepoError {
    #[error("a repository is written owner/name, such as acme/shop")]
    Shape,
    #[error("`{0}` is not a valid GitHub owner")]
    Owner(String),
    #[error("`{0}` is not a valid GitHub repository name")]
    Name(String),
}

/// A GitHub repository, `owner/name`. Compared case-insensitively, as GitHub does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RepoRef {
    owner: String,
    name: String,
}

impl RepoRef {
    pub fn parse(text: &str) -> Result<Self, RepoError> {
        let (owner, name) = text.trim().split_once('/').ok_or(RepoError::Shape)?;
        let owner_ok = (1..=39).contains(&owner.len())
            && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !owner.starts_with('-')
            && !owner.ends_with('-');
        if !owner_ok {
            return Err(RepoError::Owner(owner.to_owned()));
        }
        let name_ok = (1..=100).contains(&name.len())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            && name != "."
            && name != "..";
        if !name_ok {
            return Err(RepoError::Name(name.to_owned()));
        }
        Ok(Self { owner: owner.to_ascii_lowercase(), name: name.to_ascii_lowercase() })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for RepoRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.owner, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the root directory must be a directory inside the repository, such as web/site: `{0}` is not")]
pub struct RootDirectoryError(String);

/// What a directory nobody can read begins with (`RootDirectory::unreadable`).
const UNREADABLE: &str = "(cannot be read: ";

/// Where in the repository a project lives (Vercel's Root Directory): `web/site`. Its config files are read
/// there, its commands run there, and what it serves is found there. Always a directory inside the
/// repository: never absolute, never `..`, never `.git`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RootDirectory(String);

impl RootDirectory {
    /// The directory `text` names, with surrounding slashes and spaces dropped, or `None` for the repository's root
    /// (empty, `/` or `.`).
    pub fn parse(text: &str) -> Result<Option<Self>, RootDirectoryError> {
        let trimmed = text.trim();
        let refused = || RootDirectoryError(trimmed.to_owned());
        // Slashes and spaces together, so what is kept has neither at its ends: a space left beside a slash would be
        // trimmed as the text is read back, which makes it another directory, or none at all.
        let path = trimmed.trim_matches(|c: char| c == '/' || c.is_whitespace());
        if trimmed.starts_with('/') && !path.is_empty() {
            return Err(refused());
        }
        if path.is_empty() || path == "." {
            return Ok(None);
        }
        let fine = path.len() <= 255
            && path.split('/').all(|segment| {
                !segment.is_empty()
                    && segment != "."
                    && segment != ".."
                    && segment != ".git"
                    && !segment.chars().any(|c| c == '\\' || c.is_control())
            });
        if fine { Ok(Some(Self(path.to_owned()))) } else { Err(refused()) }
    }

    /// Stands for a directory kept in words this release cannot read. Every build of the project fails with it by name,
    /// from its repository or from a folder (`is_unreadable`), where the repository's root in its place would build and
    /// serve what nobody asked for.
    pub fn unreadable(kept: &str) -> Self {
        let plain = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_');
        let named: String = kept.chars().filter(plain).take(50).collect();
        Self(format!("{UNREADABLE}{})", named.trim()))
    }

    /// Whether it stands for one nobody can read: said by its words, which go from the control plane to the server that
    /// builds as any other directory's do.
    pub fn is_unreadable(&self) -> bool {
        self.0.starts_with(UNREADABLE)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RootDirectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub team: TeamId,
    pub name: ProjectSlug,
    pub repo: RepoRef,
    /// `None`: the repository's root.
    pub root: Option<RootDirectory>,
    /// Who may open its previews, and its production when protected (decision 0019).
    pub access: crate::access::AccessPolicy,
    /// When its previews and its production freeze once idle (decision 0051).
    pub freeze: crate::freeze::FreezePolicy,
    /// How much memory its production and its previews get (decision 0257).
    pub memory: crate::placement::MemoryFigures,
    /// The addresses it refuses or lets in alone, and its rate limit per address (decision 0056).
    pub firewall: crate::firewall::Firewall,
    /// The branch whose deploys go to production; any other branch's are previews (decision 0065). A branch
    /// name git allows (`check_branch`).
    pub production_branch: String,
    /// Whether GitHub pushes and pull requests to non-production branches create preview deployments. Production
    /// branch pushes always deploy. Defaults to `true`.
    pub branch_previews_enabled: bool,
    /// Whether GitHub pushes create deployments at all (decision 0203). When off, production and preview pushes
    /// are skipped; a deploy someone asks for (CLI, API, dashboard) still builds. Defaults to `true`.
    pub auto_deploy: bool,
    /// The files and folders a push has to change to deploy it; none: every push does (decision 2505).
    pub deploy_paths: DeployPaths,
    /// Whether a Dockerfile deploy's one process is a worker with no HTTP `PORT` (decision 0206). Defaults to
    /// `false` (one web process, as decision 0077). Applies from the next deploy.
    pub worker_only: bool,
    /// Whether production down/up is mailed for this project (decision 0197). Defaults to `true`.
    pub uptime_alerts_enabled: bool,
    /// Whether a recovery (`back up`) is mailed after a mailed down; downs still mail when
    /// [`Self::uptime_alerts_enabled`] is on. Defaults to `true`.
    pub uptime_recovery_alerts: bool,
    /// Continuous downtime before a production-down mail, in seconds; `None` uses the team's default.
    pub downtime_alert_delay_seconds: Option<u32>,
    /// Whether deploys and promotions pause uptime mail; `None` uses the team's default.
    pub pause_alerts_during_deploy: Option<bool>,
    /// Its own install command, build command, output directory and development command, used where the repository's
    /// configuration leaves the same setting unset (decision 0098).
    pub build: crate::project_build::ProjectBuild,
    /// The id of the Vercel project it was imported from (`prj_…`), by which a `vercel.json` written for Vercel names
    /// it among its related projects (decision 0167); none for a project made on Weft.
    pub imported_from: Option<String>,
    /// That its team stopped it, and what is known of that since; none for a project that is not stopped.
    pub stopped: Option<Stop>,
    /// How many times it was stopped, also while it runs again; while it is stopped, the number of that stop.
    pub stops: u64,
    pub created_at: Timestamp,
}

/// A project's production branch when nothing else says (the PRD's "merge to main", decision 0065).
pub const DEFAULT_PRODUCTION_BRANCH: &str = "main";

impl Project {
    /// What a deploy of `branch` made now is: production's, or a preview (decision 0065).
    pub fn environment_for(&self, branch: &str) -> crate::env::EnvTarget {
        crate::env::EnvTarget::for_branch(branch, &self.production_branch)
    }

    /// Whether a push or pull-request event for `branch` should create a deployment: when nothing says to skip it
    /// ([`Self::push_skip_reason`]).
    pub fn deploys_push_of(&self, branch: &str) -> bool {
        self.push_skip_reason(branch).is_none()
    }

    /// Why a push of `branch` is skipped, if it is: the project is stopped (decision 1829), auto-deploy is off, or branch
    /// previews are off for a non-production branch. `None` when the push should deploy.
    pub fn push_skip_reason(&self, branch: &str) -> Option<String> {
        if self.stopped.is_some() {
            let name = &self.name;
            return Some(format!("it is stopped: `weft projects start {name}` starts it"));
        }
        if !self.auto_deploy {
            return Some("auto-deploy is off".to_owned());
        }
        if self.branch_previews_enabled || self.environment_for(branch) == crate::env::EnvTarget::Production {
            None
        } else {
            Some("branch previews are disabled".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::EnvTarget;
    use crate::time::Timestamp;

    fn shop(enabled: bool) -> Project {
        Project {
            id: ProjectId::parse("prj_1").unwrap(),
            team: TeamId::parse("team_a").unwrap(),
            name: ProjectSlug::parse("shop").unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            root: None,
            access: crate::access::AccessPolicy::default(),
            freeze: crate::freeze::FreezePolicy::default(),
            memory: crate::placement::MemoryFigures::default(),
            firewall: crate::firewall::Firewall::default(),
            production_branch: "main".to_owned(),
            branch_previews_enabled: enabled,
            auto_deploy: true,
            deploy_paths: Default::default(),
            worker_only: false,
            uptime_alerts_enabled: true,
            uptime_recovery_alerts: true,
            downtime_alert_delay_seconds: None,
            pause_alerts_during_deploy: None,
            build: Default::default(),
            imported_from: None,
            stopped: None,
            stops: 0,
            created_at: Timestamp::from_millis(0),
        }
    }

    #[test]
    fn branch_previews_default_to_on_and_skip_only_non_production() {
        let on = shop(true);
        assert!(on.branch_previews_enabled);
        assert!(on.auto_deploy);
        assert_eq!(on.environment_for("feature"), EnvTarget::Preview);
        assert!(on.deploys_push_of("feature"));
        assert!(on.deploys_push_of("main"));
        assert_eq!(on.push_skip_reason("feature"), None);

        let off = shop(false);
        assert!(!off.deploys_push_of("feature"));
        assert!(off.deploys_push_of("main"));
        assert_eq!(off.push_skip_reason("feature").as_deref(), Some("branch previews are disabled"));
        assert_eq!(off.push_skip_reason("main"), None);
    }

    #[test]
    fn auto_deploy_off_skips_every_branch_including_production() {
        let mut off = shop(true);
        off.auto_deploy = false;
        assert!(!off.deploys_push_of("feature"));
        assert!(!off.deploys_push_of("main"));
        assert_eq!(off.push_skip_reason("main").as_deref(), Some("auto-deploy is off"));
        assert_eq!(off.push_skip_reason("feature").as_deref(), Some("auto-deploy is off"));
    }

    #[test]
    fn reads_a_repository_as_github_writes_it() {
        let repo = RepoRef::parse("Acme-Co/Shop.Web_2").unwrap();
        assert_eq!(repo.to_string(), "acme-co/shop.web_2");
        assert_eq!((repo.owner(), repo.name()), ("acme-co", "shop.web_2"));
    }

    #[test]
    fn refuses_what_github_would_refuse() {
        assert_eq!(RepoRef::parse("shop"), Err(RepoError::Shape));
        assert_eq!(RepoRef::parse("-acme/shop"), Err(RepoError::Owner("-acme".to_owned())));
        assert_eq!(RepoRef::parse("acme/sh op"), Err(RepoError::Name("sh op".to_owned())));
        assert_eq!(RepoRef::parse("acme/.."), Err(RepoError::Name("..".to_owned())));
        assert_eq!(RepoRef::parse("acme/a/b"), Err(RepoError::Name("a/b".to_owned())));
    }

    #[test]
    fn reads_a_root_directory_inside_the_repository() {
        let root = |text: &str| RootDirectory::parse(text).map(|r| r.map(|r| r.to_string()));
        assert_eq!(root("web/site"), Ok(Some("web/site".to_owned())));
        assert_eq!(root(" apps/web/ "), Ok(Some("apps/web".to_owned())));
        assert_eq!(root("apps/my site / "), Ok(Some("apps/my site".to_owned())));
        for top in ["", "/", ".", "./"] {
            assert_eq!(root(top), Ok(None), "{top:?}");
        }
    }

    #[test]
    fn refuses_a_root_directory_that_leaves_the_repository() {
        for outside in [
            "../elsewhere",
            "web/../../etc",
            "/etc",
            "web//site",
            ".git/hooks",
            "a\\b",
            "web/./site",
            ".. /",
            ".. / /",
        ] {
            assert!(RootDirectory::parse(outside).is_err(), "{outside}");
        }
        assert!(RootDirectory::parse(&"a/".repeat(200)).is_err());
    }

    #[test]
    fn a_directory_nobody_can_read_stands_as_one_no_repository_has() {
        for kept in [".. ", "../../etc", "/etc/passwd", "", "a\\b", &"é/".repeat(200)] {
            let stands = RootDirectory::unreadable(kept);
            assert_eq!(
                RootDirectory::parse(stands.as_str()),
                Ok(Some(stands.clone())),
                "{kept:?} reads back"
            );
            assert!(!stands.as_str().contains('/'), "{stands}");
            assert!(stands.is_unreadable(), "{stands}");
        }
        assert!(!RootDirectory::parse("(site)/web").unwrap().unwrap().is_unreadable());
        assert_eq!(RootDirectory::unreadable(".. ").to_string(), "(cannot be read: ..)");
    }
}
