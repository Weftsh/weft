//! Marketplace wire types (decision 0214).

use std::fmt;

use serde::{Deserialize, Serialize};

/// One catalog template as listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceCatalogItem {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub category: String,
    pub category_label: String,
    pub status: String,
    pub exports: Vec<String>,
    pub backup_byo_s3: bool,
    pub backup_scheduled: bool,
    pub backup_restore: bool,
    pub recommended: bool,
}

/// A provisioned service as shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceServiceView {
    pub id: String,
    pub name: String,
    pub template: String,
    pub status: String,
    pub server: Option<String>,
    pub port: Option<u16>,
    pub projects: Vec<String>,
    pub has_backup_config: bool,
    pub detail: Option<String>,
}

/// Provision an Available template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProvisionMarketplaceService {
    pub template: String,
    pub name: String,
}

/// Link a service to a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkMarketplaceService {
    pub project: String,
    /// `production`, `preview`, or `both`; omitted means both.
    #[serde(default)]
    pub environment: Option<String>,
}

/// BYO-S3 backup credentials. Debug omits `access_key` and `secret`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketplaceBackupConfigBody {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub access_key: String,
    pub secret: String,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub schedule: Option<String>,
}

impl fmt::Debug for MarketplaceBackupConfigBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarketplaceBackupConfigBody")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("schedule", &self.schedule)
            .finish_non_exhaustive()
    }
}

/// Restore from a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RestoreMarketplaceService {
    pub backup: String,
}

/// What `marketplace.delete` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceServiceDeleted {
    pub service: String,
    pub deleted: bool,
}

/// One backup record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceBackupView {
    pub id: String,
    pub service: String,
    pub object_key: String,
    pub status: String,
    pub bytes: Option<u64>,
    pub created_at: u64,
    pub finished_at: Option<u64>,
    pub detail: Option<String>,
}
