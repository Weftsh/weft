//! Declarative marketplace catalog: Available templates plus ComingSoon roadmap entries for follow-on PRs.

use super::backup::BackupCapability;
use super::catalog_coming::coming_soon;
use super::template::{ConfigField, EnvExport, HealthCheck, RuntimeSpec, ServiceTemplate, TemplateId};

/// Marketplace category for browsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Database,
    Auth,
    CacheQueues,
    ObjectStorage,
    Billing,
    Webhooks,
    Analytics,
    ErrorsUptime,
    Search,
    JobsWorkflows,
    RealtimeUtilities,
    CiRunners,
}

impl Category {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Database => "database",
            Self::Auth => "auth",
            Self::CacheQueues => "cache_queues",
            Self::ObjectStorage => "object_storage",
            Self::Billing => "billing",
            Self::Webhooks => "webhooks",
            Self::Analytics => "analytics",
            Self::ErrorsUptime => "errors_uptime",
            Self::Search => "search",
            Self::JobsWorkflows => "jobs_workflows",
            Self::RealtimeUtilities => "realtime_utilities",
            Self::CiRunners => "ci_runners",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Database => "Database",
            Self::Auth => "Auth",
            Self::CacheQueues => "Cache & Queues",
            Self::ObjectStorage => "Object Storage",
            Self::Billing => "Billing",
            Self::Webhooks => "Webhooks",
            Self::Analytics => "Analytics",
            Self::ErrorsUptime => "Errors & Uptime",
            Self::Search => "Search",
            Self::JobsWorkflows => "Jobs & Workflows",
            Self::RealtimeUtilities => "Realtime & Utilities",
            Self::CiRunners => "CI Runners",
        }
    }
}

/// Whether a catalog entry can be provisioned today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TemplateStatus {
    Available,
    ComingSoon,
}

impl TemplateStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::ComingSoon => "coming_soon",
        }
    }
}

const NEON_CONFIG: &[ConfigField] = &[ConfigField {
    key: "database",
    summary: "Database name created on first start",
    required: false,
    default: Some("neondb"),
}];

const NEON_EXPORTS: &[EnvExport] =
    &[EnvExport { name: "DATABASE_URL", summary: "Postgres connection URL for the linked project" }];

const NEON_RUNTIME: RuntimeSpec = RuntimeSpec {
    image: "postgres:16-alpine",
    port: 5432,
    command: &[],
    health: HealthCheck::Tcp { port: 5432 },
};

/// Built at first use so catalog construction runs once. Self-Hosted Neon is Coming Soon until Phase 2
/// wires the agent runtime and live BYO-S3 `pg_dump`/`pg_restore` (decision 0214); runtime metadata stays
/// so Phase 2 can flip status to Available without reshaping the entry.
pub fn catalog_entries() -> &'static [ServiceTemplate] {
    use std::sync::OnceLock;
    static ENTRIES: OnceLock<Vec<ServiceTemplate>> = OnceLock::new();
    ENTRIES.get_or_init(build_catalog).as_slice()
}

/// Alias kept for docs and imports that expect a catalog constant name.
pub fn catalog() -> &'static [ServiceTemplate] {
    catalog_entries()
}

pub fn catalog_entry(template: &TemplateId) -> Option<&'static ServiceTemplate> {
    catalog_entries().iter().find(|entry| &entry.id == template)
}

fn build_catalog() -> Vec<ServiceTemplate> {
    let mut entries = vec![ServiceTemplate {
        id: TemplateId::for_catalog("neon"),
        name: "Self-Hosted Neon",
        summary: "Postgres on your server with auto-wired DATABASE_URL and BYO-S3 backup & one-click restore",
        category: Category::Database,
        status: TemplateStatus::ComingSoon,
        runtime: Some(NEON_RUNTIME),
        config: NEON_CONFIG,
        exports: NEON_EXPORTS,
        backup: BackupCapability::FULL,
        recommended: true,
    }];
    entries.extend(coming_soon());
    entries
}
