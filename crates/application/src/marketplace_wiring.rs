//! Env wiring and shown helpers when marketplace services are linked, unlinked, or deleted (decision 0214).

use weft_domain::marketplace::{MarketplaceLink, MarketplaceService, catalog_entry};
use weft_domain::{EnvTarget, ProjectId, ProjectSlug};
use weft_ports::{Clock, EnvStore, Ids, MarketplaceStore, ProjectStore, ProjectStoreError, Sealer};

use crate::env_vars::EnvVars;

use super::{Marketplace, MarketplaceError, ShownService, password_context};

impl<M, P, E, X, C, I> Marketplace<'_, M, P, E, X, C, I>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
{
    pub(super) async fn clear_exports_for_targets(
        &self,
        service: &MarketplaceService,
        project: &ProjectId,
        targets: &[EnvTarget],
    ) -> Result<(), MarketplaceError> {
        let exports = self.exports_for(service)?;
        let env = EnvVars { store: self.env, sealer: self.sealer, clock: self.clock };
        for target in targets {
            for export in &exports {
                let _ = env.unset_target(project, &export.name, *target).await?;
            }
        }
        Ok(())
    }

    pub(super) async fn clear_exports_for_links(
        &self,
        service: &MarketplaceService,
        links: impl IntoIterator<Item = MarketplaceLink>,
    ) -> Result<(), MarketplaceError> {
        let exports = self.exports_for(service)?;
        let env = EnvVars { store: self.env, sealer: self.sealer, clock: self.clock };
        for link in links {
            for export in &exports {
                let _ = env.unset_target(&link.project, &export.name, link.target).await?;
            }
        }
        Ok(())
    }

    pub(super) fn linked_targets_for(
        service: &MarketplaceService,
        project: &ProjectId,
        requested: &[EnvTarget],
    ) -> Vec<EnvTarget> {
        requested
            .iter()
            .copied()
            .filter(|target| {
                service.links.iter().any(|link| &link.project == project && link.target == *target)
            })
            .collect()
    }

    pub(super) async fn shown(
        &self,
        team: &weft_domain::TeamId,
        service: MarketplaceService,
    ) -> Result<ShownService, MarketplaceError> {
        let projects = self
            .projects
            .list(team)
            .await
            .map_err(|e: ProjectStoreError| MarketplaceError::Unavailable(e.to_string()))?;
        let has_backup_config = self.services.backup_config(&service.id).await?.is_some();
        Ok(Self::shown_with(&projects, service, has_backup_config))
    }

    pub(super) fn shown_with(
        projects: &[weft_domain::Project],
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

    pub(super) fn exports_for(
        &self,
        service: &MarketplaceService,
    ) -> Result<Vec<weft_domain::marketplace::ExportedEnv>, MarketplaceError> {
        let entry = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        let password = self
            .sealer
            .open(&service.sealed_password, &password_context(&service.id))
            .map_err(|_| MarketplaceError::Sealed)?;
        let port = service.port.unwrap_or(5432);
        let mut out = Vec::new();
        for export in entry.exports {
            let value = if export.name == "DATABASE_URL" {
                MarketplaceService::postgres_url("weft", &password, "127.0.0.1", port, "neondb")
            } else {
                continue;
            };
            out.push(weft_domain::marketplace::ExportedEnv { name: export.name.to_owned(), value });
        }
        Ok(out)
    }
}
