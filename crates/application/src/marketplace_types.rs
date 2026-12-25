//! View types for marketplace use cases.

use std::fmt;

use weft_domain::marketplace::{BackupCapability, ListedService, ServiceTemplate};
use weft_domain::{Project, ProjectSlug};

/// BYO-S3 backup credentials and options for [`super::marketplace::Marketplace::configure_backup`].
/// Debug omits `access_key` and `secret` so a log or failed assertion never prints them.
#[derive(Clone, PartialEq, Eq)]
pub struct ConfigureBackup {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: Option<String>,
    pub access_key: String,
    pub secret: String,
    pub schedule: Option<String>,
}

impl fmt::Debug for ConfigureBackup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConfigureBackup")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("schedule", &self.schedule)
            .finish_non_exhaustive()
    }
}

/// Catalog row for the API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub category: String,
    pub category_label: String,
    pub status: String,
    pub exports: Vec<String>,
    pub backup: BackupCapability,
    pub recommended: bool,
}

impl From<&ServiceTemplate> for CatalogItem {
    fn from(template: &ServiceTemplate) -> Self {
        Self {
            id: template.id.to_string(),
            name: template.name.to_owned(),
            summary: template.summary.to_owned(),
            category: template.category.as_str().to_owned(),
            category_label: template.category.label().to_owned(),
            status: template.status.as_str().to_owned(),
            exports: template.exports.iter().map(|e| e.name.to_owned()).collect(),
            backup: template.backup,
            recommended: template.recommended,
        }
    }
}

/// A service as shown, with linked project names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownService {
    pub service: ListedService,
    pub projects: Vec<ProjectSlug>,
    pub has_backup_config: bool,
}

impl ShownService {
    /// `service` with the names of those of its team's `projects` it is linked to.
    pub fn of(service: ListedService, projects: &[Project], has_backup_config: bool) -> Self {
        let mut names: Vec<ProjectSlug> = service
            .links
            .iter()
            .filter_map(|link| projects.iter().find(|p| p.id == link.project).map(|p| p.name.clone()))
            .collect();
        names.sort();
        names.dedup();
        Self { service, projects: names, has_backup_config }
    }
}
