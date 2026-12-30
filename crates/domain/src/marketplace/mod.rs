//! The Weft Marketplace (decision 0214): a curated catalog of self-hosted services a team provisions on its
//! own servers, links into projects (env vars wired automatically), and — for stateful templates — backs up to
//! and restores from the team's own S3-compatible bucket.

mod backup;
mod catalog;
mod catalog_coming;
mod instance;
mod name;
mod postgres;
mod schedule;
mod status;
mod template;
mod work;

pub use backup::{
    BackupCapability, BackupKey, BackupRecord, BackupState, BackupsTo, CannotRestore, Dump, MAX_BACKUPS_KEPT,
    MAX_BACKUPS_OF_DELETED, MAX_FAILURES_KEPT, MarketplaceBackupConfig, Sha256Hex, same_bucket, to_forget,
};
pub use catalog::{Category, TemplateStatus, catalog, catalog_entries, catalog_entry};
pub use instance::{
    ExportedEnv, ListedService, MarketplaceLink, MarketplaceService, PortTaken, ServiceChange, service_host,
};
pub use name::{MAX_SERVICE_NAME_LEN, MAX_SERVICES, MarketplaceName, MarketplaceNameError};
pub use schedule::{NEVER, next_due};
pub use status::{ServiceEvent, ServiceStatus, TRANSITIONS};
pub use template::{
    ConfigField, Door, Dumps, EnvExport, HealthCheck, ImageFile, NOTHING_TO_RESTORE, Pattern, RestoreBy,
    RuntimeSpec, ServiceTemplate, TemplateId, TemplateIdError, UnknownWord, Variable, VariableValue, filled,
};
pub use work::{Deletion, NewWork, RecordEnd, ServiceWork, WORK_LASTS, WorkEnd};

#[cfg(test)]
#[path = "marketplace_tests.rs"]
mod tests;
