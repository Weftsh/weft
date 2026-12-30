//! Marketplace wire types (decision 0214).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::RedeployView;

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
    /// The memory a service of it takes on its server. Absent for an app that has no template yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
    /// What of yours a backup of it has in it, where that is worth knowing before one is set up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_holds: Option<String>,
}

/// A provisioned service as shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceServiceView {
    pub id: String,
    pub name: String,
    pub template: String,
    pub status: String,
    /// The server it runs on.
    pub server: Option<String>,
    /// When that server last called, while it is offline: `status` is what it last was, and nothing is known since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_silent_since: Option<u64>,
    pub port: Option<u16>,
    pub projects: Vec<String>,
    pub has_backup_config: bool,
    /// The bucket its backups go to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_bucket: Option<String>,
    /// Whether that is the team's own bucket, opened with the key the team has for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_bucket: bool,
    /// Whether the team has another bucket by now, or none: nothing is backed up until the service is given a bucket again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bucket_changed: bool,
    /// When it is backed up by itself, as five cron fields; absent means only when asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_schedule: Option<String>,
    /// What of yours its backups have in them, as its template in the catalog says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_holds: Option<String>,
    /// The `https://` address people open it at. Absent for a service that is not opened in a browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Whether its template has a newer image, which opens the data the service has.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub newer_image: bool,
    pub detail: Option<String>,
}

/// Provision an Available template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProvisionMarketplaceService {
    pub template: String,
    pub name: String,
    /// The id of the team's server to put it on; absent means the one with the most free memory that can run it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
}

/// How to link a service to a project: the body of `marketplace.link`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkMarketplaceService {
    /// `production`, `preview`, or `both`; absent means production alone, as a preview, which any branch gets, would
    /// otherwise read and write production's own data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// Say what would change, with the same checks, and change nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// Change the variables only: what runs keeps the values it was built with until its next deploy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_redeploy: bool,
}

/// The query of `marketplace.unlink`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UnlinkMarketplaceService {
    /// `production`, `preview`, or `both`; absent means wherever it is linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// Say what would change, and change nothing.
    #[serde(default)]
    pub dry_run: bool,
    /// Change the variables only: what runs keeps the values it was built with until its next deploy.
    #[serde(default)]
    pub no_redeploy: bool,
}

/// The query of `marketplace.delete`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteMarketplaceService {
    /// Delete it without a last backup: what was written since its newest complete one is lost. Left out, a service that has
    /// run and cannot be backed up is not deleted.
    #[serde(default)]
    pub without_backup: bool,
    /// Say what would change, and change nothing.
    #[serde(default)]
    pub dry_run: bool,
    /// Change the variables only: what runs keeps the values it was built with until its next deploy.
    #[serde(default)]
    pub no_redeploy: bool,
}

/// What `marketplace.link` and `marketplace.unlink` did, or in a dry run would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceRewired {
    /// The service, as it stands after it.
    pub service: MarketplaceServiceView,
    pub project: String,
    /// The project's environments whose variables are not as they were.
    pub environments: Vec<String>,
    /// Whether this is what a dry run would have done: nothing was changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// The deploys the change started (in a dry run, would start) so that what runs takes it (decision 0109).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redeploys: Vec<RedeployView>,
    /// What still runs on the old values, each with why and what to do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// One project a deleted service was linked to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceLetGo {
    pub project: String,
    /// The environments its variables were taken out of.
    pub environments: Vec<String>,
}

/// Where a service is backed up to: the team's own bucket, or another with its key. Debug omits `access_key` and `secret`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MarketplaceBackupConfigBody {
    /// The bucket the team has connected, with the key it has there, in place of an endpoint, a region, a bucket and keys,
    /// which are all needed without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_bucket: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<String>,
}

impl fmt::Debug for MarketplaceBackupConfigBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarketplaceBackupConfigBody")
            .field("own_bucket", &self.own_bucket)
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

/// The backup made of a service before it is deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceLastBackup {
    /// None in a dry run, which begins none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The bucket it goes to, at `object` below the service's prefix.
    pub bucket: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
}

/// What `marketplace.delete` did, or in a dry run would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceServiceDeleted {
    pub service: String,
    /// Whether it is deleted, or in a dry run would be. Not while its last backup is under way, nor where there is none.
    pub deleted: bool,
    /// The backup that is made first: the service is deleted once that is complete, and stays as it is if it fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_backup: Option<MarketplaceLastBackup>,
    /// What is lost with it, where `without_backup` was said and something is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loses: Option<String>,
    /// The projects whose variables it took away.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<MarketplaceLetGo>,
    /// Whether this is what a dry run would have done: nothing was changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// The deploys the change started (in a dry run, would start) so that what runs takes it (decision 0109).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redeploys: Vec<RedeployView>,
    /// What still runs on the old values, each with why and what to do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// One backup of a service, which the service may be deleted since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MarketplaceBackupView {
    pub id: String,
    pub service: String,
    /// The service's name when it was made: another than the service asked about where that one was deleted, and its dump
    /// can be restored into this one.
    pub service_name: String,
    /// The bucket it is in, at `object_key` below the service's prefix.
    pub bucket: String,
    pub object_key: String,
    /// `pending`, `complete` or `failed`.
    pub status: String,
    pub bytes: Option<u64>,
    pub created_at: u64,
    pub finished_at: Option<u64>,
    pub detail: Option<String>,
}
