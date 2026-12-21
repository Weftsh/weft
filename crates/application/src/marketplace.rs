//! Marketplace services (decision 0214).

use std::collections::BTreeMap;

use weft_domain::marketplace::{
    BackupRecord, BackupStatus, MarketplaceBackupConfig, MarketplaceLink, MarketplaceName,
    MarketplaceService, ServiceChange, ServiceStatus, TemplateId, TemplateStatus, catalog_entries,
    catalog_entry,
};
use weft_domain::{
    BackupId, BucketPlace, EnvTarget, ProjectSlug, ServerId, ServiceId, TeamId, check_bucket_keys,
};
use weft_ports::{Clock, EnvStore, Ids, MarketplaceStore, ProjectStore, ProjectStoreError, Sealer};

use crate::env_vars::EnvVars;

#[path = "marketplace_error.rs"]
mod marketplace_error;
#[path = "marketplace_types.rs"]
mod marketplace_types;
pub use marketplace_error::MarketplaceError;
pub use marketplace_types::{CatalogItem, ConfigureBackup, ShownService};

/// Ports the marketplace use cases need.
#[derive(Debug)]
pub struct Marketplace<'a, M, P, E, X: ?Sized, C: ?Sized, I: ?Sized> {
    pub services: &'a M,
    pub projects: &'a P,
    pub env: &'a E,
    pub sealer: &'a X,
    pub clock: &'a C,
    pub ids: &'a I,
}

/// Marketplace wired with the platform's sealer, clock and ids (control plane and tests).
pub type TeamMarketplace<'a, M, P, E> = Marketplace<'a, M, P, E, dyn Sealer, dyn Clock, dyn Ids>;

impl<M, P, E, X, C, I> Marketplace<'_, M, P, E, X, C, I>
where
    M: MarketplaceStore,
    P: ProjectStore,
    E: EnvStore,
    X: Sealer + ?Sized,
    C: Clock + ?Sized,
    I: Ids + ?Sized,
{
    pub fn catalog(&self) -> Vec<CatalogItem> {
        catalog_entries().iter().map(CatalogItem::from).collect()
    }

    pub async fn list(&self, team: &TeamId) -> Result<Vec<ShownService>, MarketplaceError> {
        let services = self.services.of_team(team).await?;
        let mut shown = Vec::with_capacity(services.len());
        for service in services {
            shown.push(self.shown(team, service).await?);
        }
        Ok(shown)
    }

    pub async fn show(&self, team: &TeamId, name: &str) -> Result<ShownService, MarketplaceError> {
        let service = self.require(team, name).await?;
        self.shown(team, service).await
    }

    pub async fn provision(
        &self,
        team: &TeamId,
        template: &str,
        name: &str,
        _config: BTreeMap<String, String>,
        server: Option<ServerId>,
    ) -> Result<ShownService, MarketplaceError> {
        let template_id = TemplateId::parse(template)?;
        let entry = catalog_entry(&template_id)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(template.to_owned()))?;
        if entry.status != TemplateStatus::Available {
            return Err(MarketplaceError::ComingSoon(template.to_owned()));
        }
        let name = MarketplaceName::parse(name)?;
        let id = ServiceId::parse(&self.ids.next("svc"))
            .map_err(|e| MarketplaceError::Unavailable(e.to_string()))?;
        let password = self.ids.next("pw").replace('_', "");
        let sealed_password = self.sealer.seal(&password, &password_context(&id));
        let service = MarketplaceService {
            id: id.clone(),
            team: team.clone(),
            name,
            template: template_id,
            status: ServiceStatus::Provisioning,
            server,
            port: entry.runtime.as_ref().map(|r| r.port),
            sealed_password,
            links: Default::default(),
            created_at: self.clock.now(),
            detail: None,
        };
        self.services.create(service.clone()).await?;
        self.shown(team, service).await
    }

    pub async fn delete(&self, team: &TeamId, name: &str) -> Result<bool, MarketplaceError> {
        Ok(self.services.delete(team, &MarketplaceName::parse(name)?).await?)
    }

    pub async fn link(
        &self,
        team: &TeamId,
        name: &str,
        project: &str,
        targets: &str,
    ) -> Result<ShownService, MarketplaceError> {
        let project = self.project(team, project).await?;
        let targets = parse_targets(targets)?;
        let service = self.require(team, name).await?;
        let exports = self.exports_for(&service)?;
        let env = EnvVars { store: self.env, sealer: self.sealer, clock: self.clock };
        for target in &targets {
            let link = MarketplaceLink { project: project.id.clone(), target: *target };
            self.services
                .change(team, &service.name, ServiceChange::Link(link))
                .await?
                .ok_or_else(|| MarketplaceError::NoService(name.to_owned()))?;
        }
        let target_list = targets.iter().map(|t| t.as_str()).collect::<Vec<_>>().join(",");
        for export in exports {
            env.set(&project.id, &export.name, &export.value, &target_list, true).await?;
        }
        self.show(team, name).await
    }

    pub async fn unlink(
        &self,
        team: &TeamId,
        name: &str,
        project: &str,
        targets: &str,
    ) -> Result<ShownService, MarketplaceError> {
        let project = self.project(team, project).await?;
        let targets = parse_targets(targets)?;
        let service = self.require(team, name).await?;
        let entry = catalog_entry(&service.template);
        let env = EnvVars { store: self.env, sealer: self.sealer, clock: self.clock };
        for target in targets {
            self.services
                .change(team, &service.name, ServiceChange::Unlink { project: project.id.clone(), target })
                .await?
                .ok_or_else(|| MarketplaceError::NoService(name.to_owned()))?;
        }
        if let Some(entry) = entry {
            for export in entry.exports {
                let _ = env.unset(&project.id, export.name).await?;
            }
        }
        self.show(team, name).await
    }

    pub async fn configure_backup(
        &self,
        team: &TeamId,
        name: &str,
        input: ConfigureBackup,
    ) -> Result<ShownService, MarketplaceError> {
        let service = self.require(team, name).await?;
        let entry = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        if !entry.backup.byo_s3 {
            return Err(MarketplaceError::NoBackup(service.template.to_string()));
        }
        check_bucket_keys(&input.access_key, &input.secret)?;
        let place =
            BucketPlace::parse(&input.endpoint, &input.region, &input.bucket, input.prefix.as_deref())?;
        let access_key = input.access_key.trim();
        let sealed_secret =
            self.sealer.seal(input.secret.trim(), &backup_secret_context(&service.id, access_key));
        self.services
            .set_backup_config(MarketplaceBackupConfig {
                service: service.id.clone(),
                team: team.clone(),
                place,
                access_key: access_key.to_owned(),
                sealed_secret,
                schedule: input.schedule,
                connected_at: self.clock.now(),
            })
            .await?;
        self.shown(team, service).await
    }

    pub async fn backup(&self, team: &TeamId, name: &str) -> Result<BackupRecord, MarketplaceError> {
        let service = self.require(team, name).await?;
        let entry = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        if !entry.backup.byo_s3 {
            return Err(MarketplaceError::NoBackup(service.template.to_string()));
        }
        if self.services.backup_config(&service.id).await?.is_none() {
            return Err(MarketplaceError::BackupNotConfigured(name.to_owned()));
        }
        let id = BackupId::parse(&self.ids.next("bak"))
            .map_err(|e| MarketplaceError::Unavailable(e.to_string()))?;
        let now = self.clock.now();
        let record = BackupRecord {
            id: id.clone(),
            service: service.id.clone(),
            team: team.clone(),
            object_key: format!(
                "marketplace/{}/{}/{}.dump",
                team.as_str(),
                service.name.as_str(),
                id.as_str()
            ),
            status: BackupStatus::Pending,
            bytes: None,
            created_at: now,
            finished_at: None,
            detail: None,
        };
        self.services.add_backup(record.clone()).await?;
        self.services.change(team, &service.name, ServiceChange::Status(ServiceStatus::BackingUp)).await?;
        Ok(record)
    }

    pub async fn restore(
        &self,
        team: &TeamId,
        name: &str,
        backup_id: &str,
    ) -> Result<BackupRecord, MarketplaceError> {
        let service = self.require(team, name).await?;
        let entry = catalog_entry(&service.template)
            .ok_or_else(|| MarketplaceError::UnknownTemplate(service.template.to_string()))?;
        if !entry.backup.restore {
            return Err(MarketplaceError::NoBackup(service.template.to_string()));
        }
        if self.services.backup_config(&service.id).await?.is_none() {
            return Err(MarketplaceError::BackupNotConfigured(name.to_owned()));
        }
        let id =
            BackupId::parse(backup_id).map_err(|_| MarketplaceError::NoBackupRecord(backup_id.to_owned()))?;
        let record = self
            .services
            .find_backup(team, &id)
            .await?
            .ok_or_else(|| MarketplaceError::NoBackupRecord(backup_id.to_owned()))?;
        if record.service != service.id {
            return Err(MarketplaceError::NoBackupRecord(backup_id.to_owned()));
        }
        if record.status != BackupStatus::Complete {
            return Err(MarketplaceError::BackupNotReady(backup_id.to_owned()));
        }
        self.services.change(team, &service.name, ServiceChange::Status(ServiceStatus::Restoring)).await?;
        Ok(record)
    }

    pub async fn list_backups(
        &self,
        team: &TeamId,
        name: &str,
    ) -> Result<Vec<BackupRecord>, MarketplaceError> {
        let service = self.require(team, name).await?;
        Ok(self.services.backups(&service.id).await?)
    }

    pub async fn mark_running(
        &self,
        team: &TeamId,
        name: &str,
        server: ServerId,
        port: u16,
    ) -> Result<ShownService, MarketplaceError> {
        let changed = self
            .services
            .change(team, &MarketplaceName::parse(name)?, ServiceChange::Server { server, port })
            .await?
            .ok_or_else(|| MarketplaceError::NoService(name.to_owned()))?;
        self.shown(team, changed).await
    }

    pub async fn complete_backup(
        &self,
        team: &TeamId,
        name: &str,
        backup_id: &BackupId,
        bytes: u64,
    ) -> Result<BackupRecord, MarketplaceError> {
        let service = self.require(team, name).await?;
        let now = self.clock.now();
        let updated = self
            .services
            .update_backup(backup_id, BackupStatus::Complete, Some(bytes), Some(now), None)
            .await?
            .ok_or_else(|| MarketplaceError::NoBackupRecord(backup_id.to_string()))?;
        self.services.change(team, &service.name, ServiceChange::Status(ServiceStatus::Running)).await?;
        Ok(updated)
    }

    async fn require(&self, team: &TeamId, name: &str) -> Result<MarketplaceService, MarketplaceError> {
        let parsed = MarketplaceName::parse(name)?;
        self.services.find(team, &parsed).await?.ok_or_else(|| MarketplaceError::NoService(name.to_owned()))
    }

    async fn project(&self, team: &TeamId, name: &str) -> Result<weft_domain::Project, MarketplaceError> {
        let slug = ProjectSlug::parse(name).map_err(|_| MarketplaceError::NoProject(name.to_owned()))?;
        self.projects
            .find(team, &slug)
            .await
            .map_err(|e: ProjectStoreError| MarketplaceError::Unavailable(e.to_string()))?
            .ok_or_else(|| MarketplaceError::NoProject(name.to_owned()))
    }

    async fn shown(
        &self,
        team: &TeamId,
        service: MarketplaceService,
    ) -> Result<ShownService, MarketplaceError> {
        let projects = self
            .projects
            .list(team)
            .await
            .map_err(|e: ProjectStoreError| MarketplaceError::Unavailable(e.to_string()))?;
        let mut names: Vec<ProjectSlug> = service
            .links
            .iter()
            .filter_map(|link| projects.iter().find(|p| p.id == link.project).map(|p| p.name.clone()))
            .collect();
        names.sort();
        names.dedup();
        let has_backup_config = self.services.backup_config(&service.id).await?.is_some();
        Ok(ShownService { service, projects: names, has_backup_config })
    }

    fn exports_for(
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
pub fn password_context(service: &ServiceId) -> String {
    format!("marketplace-password/{service}")
}

pub fn backup_secret_context(service: &ServiceId, access_key: &str) -> String {
    format!("marketplace-backup/{service}/{access_key}")
}

fn parse_targets(targets: &str) -> Result<Vec<EnvTarget>, MarketplaceError> {
    Ok(EnvTarget::parse_list(targets)
        .map_err(|_| MarketplaceError::BadTarget(targets.to_owned()))?
        .into_iter()
        .collect())
}

#[cfg(test)]
#[path = "marketplace_tests.rs"]
mod tests;
