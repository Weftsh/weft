//! View types for marketplace use cases.

use std::fmt;

use weft_domain::marketplace::{
    BackupCapability, BackupsTo, ListedService, ServiceTemplate, catalog_entry, service_host,
};
use weft_domain::{BucketError, BucketPlace, Connection, Project, ProjectSlug, Timestamp, check_bucket_keys};

use crate::BucketAccess;

/// Where a service is to be backed up to, and when, for [`super::marketplace::Marketplace::configure_backup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigureBackup {
    pub bucket: BackupBucket,
    pub schedule: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupBucket {
    /// The one the team has connected, opened with the key it has there.
    Teams,
    Given(GivenBucket),
}

/// A bucket with a key of its own. Debug omits `access_key` and `secret` so a log or failed assertion never prints them.
#[derive(Clone, PartialEq, Eq)]
pub struct GivenBucket {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: Option<String>,
    pub access_key: String,
    pub secret: String,
}

impl GivenBucket {
    pub(super) fn access(self) -> Result<BucketAccess, BucketError> {
        check_bucket_keys(&self.access_key, &self.secret)?;
        let place = BucketPlace::parse(&self.endpoint, &self.region, &self.bucket, self.prefix.as_deref())?;
        let (access_key, secret) = (self.access_key.trim().to_owned(), self.secret.trim().to_owned());
        Ok(BucketAccess { place, access_key, secret })
    }
}

impl fmt::Debug for GivenBucket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GivenBucket")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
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
    /// What a service of it takes of its server; none is known without a template to run.
    pub memory_mb: Option<u64>,
    pub backup_holds: Option<&'static str>,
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
            memory_mb: template.runtime.as_ref().map(|runtime| runtime.limits.memory_mb),
            backup_holds: template.backup_holds,
        }
    }
}

/// A service as shown, with linked project names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownService {
    pub service: ListedService,
    pub projects: Vec<ProjectSlug>,
    /// The bucket its backups go to, if it has one.
    pub backups_to: Option<BackupsTo>,
    /// Whether nothing goes there any more, as the team has another bucket than the one it was.
    pub bucket_changed: bool,
    /// When its server last called, while that is offline: nothing is known of the service since.
    pub server_silent_since: Option<Timestamp>,
    /// Whether people open it at an address of its own.
    pub has_door: bool,
    /// Whether its template has a newer image that opens its data.
    pub newer_image: bool,
    /// What of the person's its backups have in them.
    pub backup_holds: Option<&'static str>,
}

impl ShownService {
    /// `service` as shown at `now`, with the names of those of its team's `projects` it is linked to. `team_bucket` is
    /// the one its team has connected, and `server_called` when its server last did.
    pub fn of(
        service: ListedService,
        projects: &[Project],
        backups_to: Option<BackupsTo>,
        team_bucket: Option<&BucketPlace>,
        server_called: Option<Timestamp>,
        now: Timestamp,
    ) -> Self {
        let mut names: Vec<ProjectSlug> = service
            .links
            .iter()
            .filter_map(|link| projects.iter().find(|p| p.id == link.project).map(|p| p.name.clone()))
            .collect();
        names.sort();
        names.dedup();
        let server_silent_since = server_called.filter(|at| Connection::by(*at, now) == Connection::Offline);
        let bucket_changed = backups_to.as_ref().is_some_and(|to| to.changed(team_bucket));
        let template = catalog_entry(&service.template);
        let shown = Self {
            service,
            projects: names,
            backups_to,
            bucket_changed,
            server_silent_since,
            has_door: false,
            newer_image: false,
            backup_holds: None,
        };
        // One the catalog has no template for any more is said none of it.
        match template {
            Some(template) => shown.as_said_by(template),
            None => shown,
        }
    }

    /// The same service with what `template` says of it.
    pub fn as_said_by(self, template: &ServiceTemplate) -> Self {
        Self {
            has_door: template.door.is_some(),
            newer_image: template.has_newer_than(self.service.image.as_deref()),
            backup_holds: template.backup_holds,
            ..self
        }
    }

    /// Where people open it, if they do.
    pub fn address(&self, platform_domain: &str) -> Option<String> {
        let host = || service_host(&self.service.name, &self.service.id, platform_domain);
        self.has_door.then(|| format!("https://{}", host()))
    }
}
