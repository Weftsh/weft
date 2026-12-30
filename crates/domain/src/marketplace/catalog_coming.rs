//! Coming Soon catalog slots for follow-on PRs (decision 0214). Kept apart so `build_catalog` stays short.

use super::backup::BackupCapability;
use super::catalog::{Category, TemplateStatus};
use super::template::{ServiceTemplate, TemplateId};

fn id(template: &'static str) -> TemplateId {
    TemplateId::for_catalog(template)
}

fn coming(
    template: &'static str,
    name: &'static str,
    summary: &'static str,
    category: Category,
    recommended: bool,
) -> ServiceTemplate {
    ServiceTemplate {
        id: id(template),
        name,
        summary,
        category,
        status: TemplateStatus::ComingSoon,
        runtime: None,
        config: &[],
        exports: &[],
        backup: BackupCapability::NONE,
        recommended,
        door: None,
        updates_in_place: false,
        runs_commands: false,
        backup_holds: None,
    }
}

pub(super) fn coming_soon() -> Vec<ServiceTemplate> {
    let mut entries = platform_services();
    entries.extend(jobs_and_utilities());
    entries
}

fn platform_services() -> Vec<ServiceTemplate> {
    vec![
        coming("logto", "Logto", "Open-code auth and user management", Category::Auth, false),
        coming("authentik", "Authentik", "Identity provider and SSO", Category::Auth, false),
        coming(
            "valkey",
            "Valkey",
            "In-memory cache and queues (Redis-compatible)",
            Category::CacheQueues,
            true,
        ),
        coming(
            "garage",
            "Garage",
            "S3-compatible object storage across your servers",
            Category::ObjectStorage,
            false,
        ),
        coming(
            "seaweedfs",
            "SeaweedFS",
            "Distributed object and file storage",
            Category::ObjectStorage,
            false,
        ),
        coming("lago", "Lago", "Usage-based billing and metering", Category::Billing, false),
        // Recommended webhooks primitive for most teams.
        coming(
            "svix",
            "Svix",
            "Webhooks as a service: deliver, retry, and verify outbound events",
            Category::Webhooks,
            true,
        ),
        coming("umami", "Umami", "Privacy-friendly web analytics", Category::Analytics, false),
        coming("plausible-ce", "Plausible CE", "Community Edition web analytics", Category::Analytics, false),
        coming("glitchtip", "GlitchTip", "Error tracking (Sentry-compatible)", Category::ErrorsUptime, false),
        coming(
            "uptime-kuma",
            "Uptime Kuma",
            "Uptime monitoring and status pages",
            Category::ErrorsUptime,
            false,
        ),
        coming("meilisearch", "Meilisearch", "Typo-tolerant full-text search", Category::Search, false),
        coming("typesense", "Typesense", "Instant search engine", Category::Search, false),
    ]
}

fn jobs_and_utilities() -> Vec<ServiceTemplate> {
    vec![
        coming("n8n", "n8n", "Workflow automation", Category::JobsWorkflows, false),
        coming(
            "inngest",
            "Inngest",
            "Event-driven background jobs and workflows",
            Category::JobsWorkflows,
            false,
        ),
        coming(
            "trigger-dev",
            "Trigger.dev",
            "Background jobs for TypeScript apps",
            Category::JobsWorkflows,
            false,
        ),
        coming(
            "soketi",
            "Soketi",
            "Self-hosted Pusher-compatible WebSockets",
            Category::RealtimeUtilities,
            false,
        ),
        coming("listmonk", "Listmonk", "Newsletter and mailing lists", Category::RealtimeUtilities, false),
        coming(
            "gotenberg",
            "Gotenberg",
            "PDF and document conversion API",
            Category::RealtimeUtilities,
            false,
        ),
        coming(
            "actions-runner",
            "GitHub Actions runner",
            "Self-hosted runners for GitHub Actions on your Weft servers",
            Category::CiRunners,
            false,
        ),
    ]
}
