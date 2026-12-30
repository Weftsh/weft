//! Linking a service to a project and unlinking it (decision 0214); deleting it is beside this, in `marketplace_deleting`. A link writes the variables the
//! service exports in the project's environments; the store makes the links and the variables in one step, never takes
//! the place of a value the team set, and takes away only what the service wrote. Each says which environments' variables
//! are not as they were, for what runs there to be deployed again (decision 0109), and each can say it without doing it.

use std::collections::BTreeSet;

use weft_domain::marketplace::{BackupsTo, MarketplaceLink, MarketplaceService, catalog_entry};
use weft_domain::{EnvName, EnvTarget, Project, ProjectId, ServiceId, TeamId, Timestamp};
use weft_ports::{
    Clock, EnvStore, Ids, MarketplaceStore, MarketplaceStoreError, MoveStore, NewLink, ProjectStore, Sealer,
    ServerStore, SpreadStore, StorageStore, StoredEnv, Tokens,
};

use crate::env_edit::Opened;
use crate::env_vars::EnvVars;

use super::marketplace_deleting::did_not_fail_to_start;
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

impl<M, P, E, S, B, X, C, I, T> Marketplace<'_, M, P, E, S, B, X, C, I, T>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    S: ServerStore + MoveStore + SpreadStore,
    B: StorageStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
    T: Tokens + ?Sized,
{
    /// Links the service to the project in `environment`: production alone where none is named, as a preview, which
    /// any branch gets, reads and writes the very same database once it is given this. Refused where the service has no
    /// variable to write, where the project already has one of them from anywhere else, where it reaches another service on
    /// the same port, and where nothing answers for the service: production would be deployed again to find no database.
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
        if catalog_entry(&service.template).is_some_and(|entry| entry.exports.is_empty()) {
            return Err(MarketplaceError::NothingToLink);
        }
        did_not_fail_to_start(&service)?;
        if !service.status.is_usable() {
            return Err(MarketplaceError::NotNow { name: name.to_owned(), status: service.status });
        }
        let variables = self.exported(&service, &project.id, &targets)?;
        if dry_run {
            let changed = self.would_write(team, &project, &service.id, &variables).await?;
            let services = self.services.of_team(team).await?;
            if let Some(taken) = service.port_taken(&project.id, &targets, &services) {
                return Err(MarketplaceError::PortOfAnother { project: project.name, taken });
            }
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
            Err(MarketplaceStoreError::PortTaken(taken)) => {
                Err(MarketplaceError::PortOfAnother { project: project.name, taken })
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

    /// The environments of `project` that hold a variable `service` wrote.
    pub(super) async fn written_by(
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
        let backups_to = self.services.backup_config(team, &service.id).await?.as_ref().map(BackupsTo::from);
        let teams = match &backups_to {
            Some(BackupsTo { own_bucket: true, .. }) => {
                self.storage.connection(team).await.map_err(unavailable)?
            }
            _ => None,
        };
        let teams = teams.as_ref().map(|its| &its.place);
        let server_called = self.server_called(team, &service).await?;
        let now = self.clock.now();
        Ok(ShownService::of(service.into(), &projects, backups_to, teams, server_called, now))
    }

    /// When the server `service` is on last called.
    pub(super) async fn server_called(
        &self,
        team: &TeamId,
        service: &MarketplaceService,
    ) -> Result<Option<Timestamp>, MarketplaceError> {
        let Some(on) = &service.server else { return Ok(None) };
        let servers = self.servers.list(team).await.map_err(unavailable)?;
        Ok(servers.into_iter().find(|server| server.id == *on).map(|server| server.last_seen))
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
        let exports = service
            .exported(entry, &password)
            .map_err(|unknown| MarketplaceError::Unavailable(unknown.to_string()))?;
        let env = EnvVars { store: self.env, sealer: self.sealer, clock: self.clock };
        let mut variables = Vec::new();
        for export in exports {
            let name = EnvName::parse(&export.name).map_err(crate::EnvVarError::Invalid)?;
            for target in targets {
                let opened = Opened::of(*target, export.value.clone());
                variables.push(env.sealed(project, &name, &opened, false, Some(&service.id)));
            }
        }
        Ok(variables)
    }
}

pub(super) fn link_to(project: &ProjectId, target: EnvTarget) -> MarketplaceLink {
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
