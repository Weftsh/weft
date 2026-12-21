//! The Weft Marketplace (decision 0214): a curated catalog of self-hosted services a team provisions on its
//! own servers, links into projects (env vars wired automatically), and — for stateful templates — backs up to
//! and restores from the team's own S3-compatible bucket.

mod backup;
mod catalog;
mod catalog_coming;
mod instance;
mod name;
mod status;
mod template;

pub use backup::{
    BackupCapability, BackupRecord, BackupStatus, BackupUpdate, MAX_BACKUPS_KEPT, MarketplaceBackupConfig,
};
pub use catalog::{Category, TemplateStatus, catalog, catalog_entries, catalog_entry};
pub use instance::{ExportedEnv, MarketplaceLink, MarketplaceService, ServiceChange};
pub use name::{MAX_SERVICE_NAME_LEN, MAX_SERVICES, MarketplaceName, MarketplaceNameError};
pub use status::ServiceStatus;
pub use template::{
    ConfigField, EnvExport, HealthCheck, RuntimeSpec, ServiceTemplate, TemplateId, TemplateIdError,
};

#[cfg(test)]
#[path = "marketplace_tests.rs"]
mod tests;
