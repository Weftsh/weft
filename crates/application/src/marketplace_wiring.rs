//! Linking a service to a project, unlinking it, and deleting it (decision 0214). A link writes the variables the
//! service exports in the project's environments; the store makes the links and the variables in one step, never takes
//! the place of a value the team set, and takes away only what the service wrote. Each says which environments' variables
//! are not as they were, for what runs there to be deployed again (decision 0109), and each can say it without doing it.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::marketplace::{MarketplaceLink, MarketplaceService, catalog_entry};
use weft_domain::{EnvName, EnvTarget, Project, ProjectId, ProjectSlug, ServiceId, TeamId};
use weft_ports::{
    Clock, EnvStore, Ids, MarketplaceStore, MarketplaceStoreError, NewLink, ProjectStore, Sealer, StoredEnv,
    Tokens,
};

use crate::env_edit::Opened;
use crate::env_vars::EnvVars;

use super::{Marketplace, MarketplaceError, ShownService, password_context, unavailable};

/// What a link or an unlink did, or would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewired {
    /// The service, as it stands after it.
    pub service: ShownService,
    pub project: Project,
    /// The project's environments whose variables are not as they were.
    pub changed: BTreeSet<EnvTarget>,
}

impl<M, P, E, X, C, I, T> Marketplace<'_, M, P, E, X, C, I, T>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
    T: Tokens + ?Sized,
{
    /// Links the service to the project in `environment`: production alone where none is named, as a preview, which
    /// any branch gets, reads and writes the very same database once it is given this. Refused where the project already
    /// has one of the variables from anywhere else, and where nothing answers for the service: production would be deployed
    /// again to find no database.
    pub async fn link(
        &self,
        team: &TeamId,
        name: &str,
        project: &str,
        environment: Option<&str>,
        dry_run: bool,
    ) -> Result<Rewired, MarketplaceError> {
        let project = self.project(team, project).await?;
        let targets = environments(environment, [EnvTarget::Production])?;
        let mut service = self.require(team, name).await?;
        if !service.status.is_usable() {
            return Err(MarketplaceError::NotNow { name: name.to_owned(), status: service.status });
        }
        let variables = self.exported(&service, &project.id, &targets)?;
        if dry_run {
            let changed = self.would_write(team, &project, &service.id, &variables).await?;
            service.links.extend(targets.iter().map(|to| link_to(&project.id, *to)));
            return Ok(Rewired { service: self.shown(team, service).await?, project, changed });
        }
        let link = NewLink { project: project.id.clone(), targets, variables };
        match self.services.link(team, &service.name, link).await {
            Ok(Some(linked)) => {
                let changed = linked.changed;
                Ok(Rewired { service: self.shown(team, linked.service).await?, project, changed })
            }
            Ok(None) => Err(MarketplaceError::NoService(name.to_owned())),
            Err(MarketplaceStoreError::VariableTaken { name, target, by }) => {
                Err(self.taken(team, &project, name, target, by.as_ref()).await?)
            }
            Err(MarketplaceStoreError::NoProject) => {
                Err(MarketplaceError::NoProject(project.name.to_string()))
            }
            Err(other) => Err(other.into()),
        }
    }

    /// Takes the service's variables out of the project in `environment`, or wherever it is linked where none is named.
    pub async fn unlink(
        &self,
        team: &TeamId,
        name: &str,
        project: &str,
        environment: Option<&str>,
        dry_run: bool,
    ) -> Result<Rewired, MarketplaceError> {
        let project = self.project(team, project).await?;
        let targets = environments(environment, EnvTarget::ALL)?;
        let mut service = self.require(team, name).await?;
        if dry_run {
            let written = self.written_by(&service.id, &project.id).await?;
            service.links.retain(|link| link.project != project.id || !targets.contains(&link.target));
            let changed = written.intersection(&targets).copied().collect();
            return Ok(Rewired { service: self.shown(team, service).await?, project, changed });
        }
        let left = self.services.unlink(team, &service.name, &project.id, &targets).await?;
        let left = left.ok_or_else(|| MarketplaceError::NoService(name.to_owned()))?;
        Ok(Rewired { service: self.shown(team, left.service).await?, project, changed: left.changed })
    }

    /// Deletes the service, and takes its variables out of every project it is linked to: those projects, and the
    /// environments of each whose variables are not as they were. `None` when the team has no such service.
    pub async fn delete(
        &self,
        team: &TeamId,
        name: &str,
        dry_run: bool,
    ) -> Result<Option<Vec<(Project, BTreeSet<EnvTarget>)>>, MarketplaceError> {
        let parsed = weft_domain::marketplace::MarketplaceName::parse(name)?;
        let taken: BTreeSet<MarketplaceLink> = if dry_run {
            let Some(service) = self.services.find(team, &parsed).await? else { return Ok(None) };
            let mut would = BTreeSet::new();
            for project in service.links.iter().map(|link| &link.project).collect::<BTreeSet<_>>() {
                let written = self.written_by(&service.id, project).await?;
                would.extend(written.into_iter().map(|target| link_to(project, target)));
            }
            would
        } else {
            let Some(taken) = self.services.delete(team, &parsed).await? else { return Ok(None) };
            taken
        };
        let mut changed: BTreeMap<ProjectId, BTreeSet<EnvTarget>> = BTreeMap::new();
        for link in taken {
            changed.entry(link.project).or_default().insert(link.target);
        }
        let projects = self.projects.list(team).await.map_err(unavailable)?;
        let of = |project: Project| changed.remove(&project.id).map(|targets| (project, targets));
        Ok(Some(projects.into_iter().filter_map(of).collect()))
    }

    /// The environments of `project` that hold a variable `service` wrote.
    async fn written_by(
        &self,
        service: &ServiceId,
        project: &ProjectId,
    ) -> Result<BTreeSet<EnvTarget>, MarketplaceError> {
        let held = self.env.list(project).await.map_err(unavailable)?;
        Ok(held.into_iter().filter(|v| v.service.as_ref() == Some(service)).map(|v| v.target).collect())
    }

    /// Where a link would write a variable, refused for what the store would refuse it for.
    async fn would_write(
        &self,
        team: &TeamId,
        project: &Project,
        service: &ServiceId,
        variables: &[StoredEnv],
    ) -> Result<BTreeSet<EnvTarget>, MarketplaceError> {
        let held = self.env.list(&project.id).await.map_err(unavailable)?;
        let mut changed = BTreeSet::new();
        for variable in variables {
            match held.iter().find(|held| held.name == variable.name && held.target == variable.target) {
                None => {
                    changed.insert(variable.target);
                }
                Some(there) if there.service.as_ref() == Some(service) => {}
                Some(there) => {
                    let (name, by) = (variable.name.clone(), there.service.as_ref());
                    return Err(self.taken(team, project, name, variable.target, by).await?);
                }
            }
        }
        Ok(changed)
    }

    /// What someone whose link was refused reads: what is there, who put it there, and how to give the link its place.
    async fn taken(
        &self,
        team: &TeamId,
        project: &Project,
        name: EnvName,
        target: EnvTarget,
        by: Option<&ServiceId>,
    ) -> Result<MarketplaceError, MarketplaceError> {
        let project = project.name.clone();
        let by = match by {
            Some(by) => self.services.find_id(team, by).await?,
            None => None,
        };
        Ok(match by {
            Some(other) => MarketplaceError::VariableOfAnother { project, name, target, service: other.name },
            None => MarketplaceError::VariableOfTheTeam { project, name, target },
        })
    }

    pub(super) async fn shown(
        &self,
        team: &TeamId,
        service: MarketplaceService,
    ) -> Result<ShownService, MarketplaceError> {
        let projects = self.projects.list(team).await.map_err(unavailable)?;
        let has_backup_config = self.services.backup_config(team, &service.id).await?.is_some();
        Ok(Self::shown_with(&projects, service, has_backup_config))
    }

    pub(super) fn shown_with(
        projects: &[Project],
        service: MarketplaceService,
        has_backup_config: bool,
    ) -> ShownService {
        let mut names: Vec<ProjectSlug> = service
            .links
            .iter()
            .filter_map(|link| projects.iter().find(|p| p.id == link.project).map(|p| p.name.clone()))
            .collect();
        names.sort();
        names.dedup();
        ShownService { service, projects: names, has_backup_config }
    }

    /// The variables the service exports, sealed for `project` in each of `targets` and naming the service.
    fn exported(
        &self,
        service: &MarketplaceService,
        project: &ProjectId,
        targets: &BTreeSet<EnvTarget>,
    ) -> Result<Vec<StoredEnv>, MarketplaceError> {
        let entry = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        let password = self
            .sealer
            .open(&service.sealed_password, &password_context(&service.id))
            .map_err(|_| MarketplaceError::Sealed)?;
        // The container's own: the service is reached by name, not at a port of whichever server it is on.
        let port = entry.runtime.as_ref().map_or(5432, |runtime| runtime.port);
        let env = EnvVars { store: self.env, sealer: self.sealer, clock: self.clock };
        let mut variables = Vec::new();
        for export in entry.exports.iter().filter(|export| export.name == "DATABASE_URL") {
            let name = EnvName::parse(export.name).map_err(crate::EnvVarError::Invalid)?;
            let url = service.postgres_url(&password, port);
            for target in targets {
                let opened = Opened::of(*target, url.clone());
                variables.push(env.sealed(project, &name, &opened, false, Some(&service.id)));
            }
        }
        Ok(variables)
    }
}

fn link_to(project: &ProjectId, target: EnvTarget) -> MarketplaceLink {
    MarketplaceLink { project: project.clone(), target }
}

/// The environments `named` names, and `where_none` for one left out or left empty, which nobody chose.
fn environments(
    named: Option<&str>,
    where_none: impl IntoIterator<Item = EnvTarget>,
) -> Result<BTreeSet<EnvTarget>, MarketplaceError> {
    match named.map(str::trim).filter(|named| !named.is_empty()) {
        Some(named) => {
            EnvTarget::parse_list(named).map_err(|_| MarketplaceError::BadTarget(named.to_owned()))
        }
        None => Ok(where_none.into_iter().collect()),
    }
}
