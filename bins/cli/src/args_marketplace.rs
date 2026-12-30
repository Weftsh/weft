//! `weft marketplace` (decision 0214): browse curated templates, provision Available ones when the
//! catalog flips them, link projects (auto-wired env vars), and BYO-S3 backup & one-click restore.

use std::fmt;

use clap::{Args, Subcommand};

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
    /// Provision an Available marketplace template on the team. Its data is on one server alone: if that server is lost,
    /// only its backups remain (Coming soon: nothing can be provisioned yet)
    Provision {
        /// Catalog id of a template the catalog lists as available
        template: String,
        /// Lowercase letters, digits and hyphens, up to 30
        name: String,
        /// The id of the server to put it on [default: the one with the most free memory that can run it]
        #[arg(long)]
        server: Option<String>,
    },
    /// Delete a marketplace service once one last backup of it is complete, and not at all if that fails; what apps write while it is made may not be in it. Its backups stay, and another service of its template can be restored from them
    Delete {
        /// The marketplace service's name
        service: String,
        /// Delete it without a last backup: what was written since its newest complete one is lost
        #[arg(long)]
        without_backup: bool,
        /// Say what would change, and change nothing
        #[arg(long)]
        dry_run: bool,
        /// Change the variables only: what runs keeps its values until its next deploy
        #[arg(long)]
        no_redeploy: bool,
    },
    /// Link a service to a project and auto-wire its exported env vars (e.g. DATABASE_URL), never in place of one the
    /// project has (Coming soon: nothing can be provisioned yet)
    Link {
        /// The marketplace service's name
        service: String,
        /// A project's name
        project: String,
        /// production, preview, or both [default: production, as a preview would share its data]
        #[arg(long)]
        environment: Option<String>,
        /// Say what would change, and change nothing
        #[arg(long)]
        dry_run: bool,
        /// Change the variables only: what runs keeps its values until its next deploy
        #[arg(long)]
        no_redeploy: bool,
    },
    /// Unlink a project and remove the env vars this service injected
    Unlink {
        /// The marketplace service's name
        service: String,
        /// A project's name
        project: String,
        /// production, preview, or both [default: wherever it is linked]
        #[arg(long)]
        environment: Option<String>,
        /// Say what would change, and change nothing
        #[arg(long)]
        dry_run: bool,
        /// Change the variables only: what runs keeps its values until its next deploy
        #[arg(long)]
        no_redeploy: bool,
    },
    /// Say where a stateful marketplace service is backed up to: the team's own bucket, or another with its key (Coming
    /// soon: nothing can be provisioned yet)
    BackupConfig(BackupConfigArgs),
    /// Start an on-demand backup to the service's BYO-S3 bucket (Coming soon: nothing can be provisioned yet)
    Backup {
        /// The marketplace service's name
        service: String,
    },
    /// List a marketplace service's backups, and those that deleted services of its template left (newest first)
    Backups {
        /// The marketplace service's name
        service: String,
    },
    /// Restore a marketplace service from a completed backup in its bucket, in place of what it holds (Coming soon: nothing can be provisioned yet)
    Restore {
        /// The marketplace service's name
        service: String,
        /// Backup id (bak_…)
        backup: String,
    },
}

/// The team's own bucket (`--own-bucket`), or another with its key. That secret is never an argv: set `WEFT_BACKUP_SECRET` or
/// pipe one line (`--secret-stdin`). Debug omits `access_key`.
#[derive(Clone, PartialEq, Eq, Args)]
pub struct BackupConfigArgs {
    /// The marketplace service's name
    pub service: String,
    /// S3 endpoint URL
    #[arg(required_unless_present = "own_bucket", conflicts_with = "own_bucket")]
    pub endpoint: Option<String>,
    /// S3 region
    #[arg(required_unless_present = "own_bucket")]
    pub region: Option<String>,
    /// Bucket name
    #[arg(required_unless_present = "own_bucket")]
    pub bucket: Option<String>,
    /// Access key id
    #[arg(required_unless_present = "own_bucket")]
    pub access_key: Option<String>,
    /// Use the bucket the team has connected (`weft storage connect`), with its key: whoever can read that bucket can read
    /// these backups
    #[arg(long)]
    pub own_bucket: bool,
    /// Read the secret from WEFT_BACKUP_SECRET or one piped line (never an argument)
    #[arg(long, conflicts_with = "own_bucket")]
    pub secret_stdin: bool,
    /// Optional object prefix
    #[arg(long, conflicts_with = "own_bucket")]
    pub prefix: Option<String>,
    /// Cron for scheduled backups. Left out, a schedule it had is gone and it is backed up only when asked
    #[arg(long)]
    pub schedule: Option<String>,
}

impl fmt::Debug for BackupConfigArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackupConfigArgs")
            .field("service", &self.service)
            .field("own_bucket", &self.own_bucket)
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket", &self.bucket)
            .field("prefix", &self.prefix)
            .field("schedule", &self.schedule)
            .field("secret_stdin", &self.secret_stdin)
            .finish_non_exhaustive()
    }
}
