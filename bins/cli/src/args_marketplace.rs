//! `weft marketplace` (decision 0214): browse curated templates, provision Self-Hosted Neon, link
//! projects (auto-wired env vars), and BYO-S3 backup & one-click restore.

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum MarketplaceCommand {
    /// Browse curated marketplace templates (Available and Coming Soon)
    Catalog,
    /// List the team's provisioned marketplace services
    List,
    /// Show one marketplace service, its links, and whether BYO-S3 backup is configured
    Show {
        /// The marketplace service's name
        service: String,
    },
    /// Provision an Available marketplace template (Self-Hosted Neon) on the team
    Provision {
        /// Catalog id, such as neon
        template: String,
        /// Lowercase letters, digits and hyphens, up to 30
        name: String,
    },
    /// Delete a marketplace service and its backup config records
    Delete {
        /// The marketplace service's name
        service: String,
    },
    /// Link a service to a project and auto-wire its exported env vars (e.g. DATABASE_URL)
    Link {
        /// The marketplace service's name
        service: String,
        /// A project's name
        project: String,
        /// production, preview, or both (default both)
        #[arg(long)]
        environment: Option<String>,
    },
    /// Unlink a project and remove the env vars this service injected
    Unlink {
        /// The marketplace service's name
        service: String,
        /// A project's name
        project: String,
        /// production, preview, or both (default both)
        #[arg(long)]
        environment: Option<String>,
    },
    /// Configure BYO-S3 backup credentials for a stateful marketplace service
    BackupConfig {
        /// The marketplace service's name
        service: String,
        /// S3 endpoint URL
        endpoint: String,
        /// S3 region
        region: String,
        /// Bucket name
        bucket: String,
        /// Access key id
        access_key: String,
        /// Secret access key
        secret: String,
        /// Optional object prefix
        #[arg(long)]
        prefix: Option<String>,
        /// Optional cron for scheduled backups
        #[arg(long)]
        schedule: Option<String>,
    },
    /// Start an on-demand backup to the service's BYO-S3 bucket
    Backup {
        /// The marketplace service's name
        service: String,
    },
    /// List backups for a marketplace service (newest first)
    Backups {
        /// The marketplace service's name
        service: String,
    },
    /// One-click restore a marketplace service from a completed BYO-S3 backup
    Restore {
        /// The marketplace service's name
        service: String,
        /// Backup id (bak_…)
        backup: String,
    },
}
