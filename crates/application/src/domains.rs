//! A project's custom domains: production answers on each, as well as on its own URL.

use weft_domain::{CustomDomain, DomainError, Project};
use weft_ports::{DomainStore, DomainStoreError, ProjectStore};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainsError {
    #[error("{0}")]
    Invalid(#[from] DomainError),
    #[error("{domain} already belongs to {owner}: remove it there first")]
    Taken { domain: CustomDomain, owner: String },
    #[error("{0} is private: it has no public address, so it can have no domain")]
    Private(String),
    #[error("domains are unavailable right now: {0}")]
    Unavailable(String),
}

/// The ports domain use cases need, and the platform's own domains, which no project may claim.
#[derive(Debug)]
pub struct Domains<'a, D, P> {
    pub domains: &'a D,
    pub projects: &'a P,
    pub platform_domains: [&'a str; 2],
}

impl<D: DomainStore, P: ProjectStore> Domains<'_, D, P> {
    /// Production answers on `text` as well, unless the project is private (decision 0167): a private project has
    /// no public address to give it.
    pub async fn add(&self, project: &Project, text: &str) -> Result<CustomDomain, DomainsError> {
        let domain = CustomDomain::parse(text, &self.platform_domains)?;
        if project.access.private {
            return Err(DomainsError::Private(project.name.to_string()));
        }
        match self.domains.add(&project.id, &domain).await {
            Ok(()) => Ok(domain),
            Err(DomainStoreError::Taken { project: owner, .. }) => {
                let owner = if owner == project.id {
                    project.name.to_string()
                } else {
                    let found = self
                        .projects
                        .by_id(&owner)
                        .await
                        .map_err(|e| DomainsError::Unavailable(e.to_string()))?;
                    // A project of another team stays nameless.
                    found
                        .filter(|p| p.team == project.team)
                        .map_or_else(|| "another project".to_owned(), |p| p.name.to_string())
                };
                Err(DomainsError::Taken { domain, owner })
            }
            Err(DomainStoreError::Unavailable(detail)) => Err(DomainsError::Unavailable(detail)),
        }
    }

    /// Whether the project had the domain.
    pub async fn remove(&self, project: &Project, text: &str) -> Result<bool, DomainsError> {
        let domain = CustomDomain::parse(text, &[])?;
        self.domains.remove(&project.id, &domain).await.map_err(|e| DomainsError::Unavailable(e.to_string()))
    }

    pub async fn list(&self, project: &Project) -> Result<Vec<CustomDomain>, DomainsError> {
        self.domains.list(&project.id).await.map_err(|e| DomainsError::Unavailable(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::{MemoryDomains, MemoryProjects};
    use weft_domain::{ProjectId, ProjectSlug, RepoRef, TeamId, Timestamp};
    use weft_testkit::block_on;

    use super::*;

    fn project(id: &str, name: &str) -> Project {
        Project {
            id: ProjectId::parse(id).unwrap(),
            team: TeamId::first(),
            name: ProjectSlug::parse(name).unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            root: None,
            access: weft_domain::AccessPolicy::default(),
            freeze: weft_domain::FreezePolicy::default(),
            firewall: weft_domain::Firewall::default(),
            production_branch: "main".to_owned(),
            imported_from: None,
            build: Default::default(),
            created_at: Timestamp::from_millis(0),
        }
    }

    #[test]
    fn names_the_project_a_domain_already_belongs_to_only_within_its_team() {
        let (domains, projects) = (MemoryDomains::default(), MemoryProjects::default());
        let (shop, blog) = (project("prj_shop", "shop"), project("prj_blog", "blog"));
        let mut theirs = project("prj_theirs", "theirs");
        theirs.team = TeamId::parse("team_other").unwrap();
        for project in [&shop, &blog, &theirs] {
            block_on(projects.create(project.clone())).unwrap();
        }
        let use_case =
            Domains { domains: &domains, projects: &projects, platform_domains: ["weft.sh", "weft.page"] };
        block_on(use_case.add(&shop, "WWW.Shop.Example")).unwrap();
        let taken = block_on(use_case.add(&blog, "www.shop.example")).unwrap_err();
        assert_eq!(taken.to_string(), "www.shop.example already belongs to shop: remove it there first");
        let taken = block_on(use_case.add(&theirs, "www.shop.example")).unwrap_err();
        assert_eq!(
            taken.to_string(),
            "www.shop.example already belongs to another project: remove it there first",
            "another team's project is never named"
        );
        assert!(matches!(
            block_on(use_case.add(&blog, "blog.weft.sh")),
            Err(DomainsError::Invalid(DomainError::Platform(_)))
        ));
        assert!(block_on(use_case.remove(&shop, "www.shop.example")).unwrap());
        assert!(block_on(use_case.list(&shop)).unwrap().is_empty());
    }

    #[test]
    fn gives_a_private_project_no_domain() {
        let (domains, projects) = (MemoryDomains::default(), MemoryProjects::default());
        let mut api = project("prj_api", "api");
        api.access.private = true;
        let use_case =
            Domains { domains: &domains, projects: &projects, platform_domains: ["weft.sh", "weft.page"] };
        let refused = block_on(use_case.add(&api, "api.example.com")).unwrap_err();
        assert_eq!(refused.to_string(), "api is private: it has no public address, so it can have no domain");
        assert!(block_on(use_case.list(&api)).unwrap().is_empty(), "nothing kept");
    }
}
