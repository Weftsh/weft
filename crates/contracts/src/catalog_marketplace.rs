//! Marketplace operations (decision 0214): browse the catalog, provision what it lists as available, link projects, and
//! BYO-S3 backup & restore. Listed in `OPERATIONS`. While nothing is available, those that need a service say so, for the
//! agents that read them: a test holds it.

use crate::catalog_env::{DRY_RUN, NO_REDEPLOY};
use crate::effect::Effect;
use crate::operations::{Guard, Input, Method, Operation};

const SERVICE: Input =
    Input { name: "service", summary: "The marketplace service's name", required: true, flag: false };

const PROJECT: Input = Input { name: "project", summary: "A project's name", required: true, flag: false };

pub(crate) const CATALOG: Operation = Operation {
    id: "marketplace.catalog",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/marketplace/catalog",
    cli: &["marketplace", "catalog"],
    mcp_tool: "list_marketplace_catalog",
    title: "Browse marketplace templates",
    effect: Effect::READS,
    summary: "Browse curated marketplace templates (Available and Coming Soon)",
    inputs: &[],
};

pub(crate) const LIST: Operation = Operation {
    id: "marketplace.list",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/marketplace/services",
    cli: &["marketplace", "list"],
    mcp_tool: "list_marketplace_services",
    title: "List marketplace services",
    effect: Effect::READS,
    summary: "List the team's provisioned marketplace services",
    inputs: &[],
};

pub(crate) const SHOW: Operation = Operation {
    id: "marketplace.show",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/marketplace/services/{service}",
    cli: &["marketplace", "show"],
    mcp_tool: "get_marketplace_service",
    title: "Show a marketplace service",
    effect: Effect::READS,
    summary: "Show one marketplace service, its links, and whether BYO-S3 backup is configured",
    inputs: &[SERVICE],
};

pub(crate) const PROVISION: Operation = Operation {
    id: "marketplace.provision",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/marketplace/services",
    cli: &["marketplace", "provision"],
    mcp_tool: "provision_marketplace_service",
    title: "Provision a marketplace service",
    effect: Effect::ADDS.outside(),
    summary: "Provision an Available marketplace template on the team. Its data is on one server alone: if that server is lost, only its backups remain (Coming soon: nothing can be provisioned yet)",
    inputs: &[
        Input {
            name: "template",
            summary: "Catalog id of a template the catalog lists as available",
            required: true,
            flag: false,
        },
        Input {
            name: "name",
            summary: "Lowercase letters, digits and hyphens, up to 30",
            required: true,
            flag: false,
        },
        Input {
            name: "server",
            summary: "The id of the server to put it on; left out, the one with the most free memory that can run it",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const DELETE: Operation = Operation {
    id: "marketplace.delete",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/marketplace/services/{service}",
    cli: &["marketplace", "delete"],
    mcp_tool: "delete_marketplace_service",
    title: "Delete a marketplace service",
    effect: Effect::OVERWRITES,
    summary: "Delete a marketplace service once one last backup of it is complete, and not at all if that fails; what apps write while it is made may not be in it. Its backups stay, and another service of its template can be restored from them",
    inputs: &[
        SERVICE,
        Input {
            name: "without_backup",
            summary: "Delete it without a last backup: what was written since its newest complete one is lost",
            required: false,
            flag: true,
        },
        DRY_RUN,
        NO_REDEPLOY,
    ],
};

pub(crate) const LINK: Operation = Operation {
    id: "marketplace.link",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/marketplace/services/{service}/links/{project}",
    cli: &["marketplace", "link"],
    mcp_tool: "link_marketplace_service",
    title: "Link a marketplace service to a project",
    effect: Effect::OVERWRITES,
    summary: "Link a service to a project and auto-wire its exported env vars (e.g. DATABASE_URL), never in place of one the project has (Coming soon: nothing can be provisioned yet)",
    inputs: &[
        SERVICE,
        PROJECT,
        Input {
            name: "environment",
            summary: "production, preview, or both (default production: a preview would share its data)",
            required: false,
            flag: false,
        },
        DRY_RUN,
        NO_REDEPLOY,
    ],
};

pub(crate) const UNLINK: Operation = Operation {
    id: "marketplace.unlink",
    guard: Guard::Team,
    method: Method::Delete,
    path: "/v1/marketplace/services/{service}/links/{project}",
    cli: &["marketplace", "unlink"],
    mcp_tool: "unlink_marketplace_service",
    title: "Unlink a marketplace service from a project",
    effect: Effect::OVERWRITES,
    summary: "Unlink a project and remove the env vars this service injected",
    inputs: &[
        SERVICE,
        PROJECT,
        Input {
            name: "environment",
            summary: "production, preview, or both (default wherever it is linked)",
            required: false,
            flag: false,
        },
        DRY_RUN,
        NO_REDEPLOY,
    ],
};

pub(crate) const BACKUP_CONFIG: Operation = Operation {
    id: "marketplace.backup_config",
    guard: Guard::Team,
    method: Method::Put,
    path: "/v1/marketplace/services/{service}/backup",
    cli: &["marketplace", "backup-config"],
    mcp_tool: "configure_marketplace_backup",
    title: "Set up backups for a marketplace service",
    effect: Effect::OVERWRITES.outside(),
    summary: "Say where a stateful marketplace service is backed up to: the team's own bucket, or another with its key (Coming soon: nothing can be provisioned yet)",
    inputs: &[
        SERVICE,
        Input {
            name: "own_bucket",
            summary: "Use the bucket the team has connected, with its key: whoever can read it can read the backups. Give no endpoint, region, bucket, prefix or key with it",
            required: false,
            flag: true,
        },
        Input {
            name: "endpoint",
            summary: "S3 endpoint URL; needed without own_bucket, as are region, bucket, access_key and secret",
            required: false,
            flag: false,
        },
        Input { name: "region", summary: "S3 region", required: false, flag: false },
        Input { name: "bucket", summary: "Bucket name", required: false, flag: false },
        Input { name: "access_key", summary: "Access key id", required: false, flag: false },
        Input { name: "secret", summary: "Secret access key", required: false, flag: false },
        Input { name: "prefix", summary: "Optional object prefix", required: false, flag: false },
        Input {
            name: "schedule",
            summary: "Cron for scheduled backups. Left out, a schedule it had is gone and it is backed up only when asked",
            required: false,
            flag: false,
        },
    ],
};

pub(crate) const BACKUP: Operation = Operation {
    id: "marketplace.backup",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/marketplace/services/{service}/backups",
    cli: &["marketplace", "backup"],
    mcp_tool: "backup_marketplace_service",
    title: "Back up a marketplace service",
    effect: Effect::ADDS.every_time().outside(),
    summary: "Start an on-demand backup to the service's BYO-S3 bucket (Coming soon: nothing can be provisioned yet)",
    inputs: &[SERVICE],
};

pub(crate) const BACKUPS: Operation = Operation {
    id: "marketplace.backups",
    guard: Guard::Team,
    method: Method::Get,
    path: "/v1/marketplace/services/{service}/backups",
    cli: &["marketplace", "backups"],
    mcp_tool: "list_marketplace_backups",
    title: "List a marketplace service's backups",
    effect: Effect::READS,
    summary: "List a marketplace service's backups, and those that deleted services of its template left (newest first)",
    inputs: &[SERVICE],
};

pub(crate) const RESTORE: Operation = Operation {
    id: "marketplace.restore",
    guard: Guard::Team,
    method: Method::Post,
    path: "/v1/marketplace/services/{service}/restore",
    cli: &["marketplace", "restore"],
    mcp_tool: "restore_marketplace_service",
    title: "Restore a marketplace service from a backup",
    effect: Effect::OVERWRITES.every_time().outside(),
    summary: "Restore a marketplace service from a completed backup in its bucket, in place of what it holds (Coming soon: nothing can be provisioned yet)",
    inputs: &[SERVICE, Input { name: "backup", summary: "Backup id (bak_…)", required: true, flag: false }],
};
