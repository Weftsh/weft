//! `weft marketplace` (decision 0214): curated services on the team's servers.

use std::io::BufRead;

use weft_contracts::{
    ApiError, LinkMarketplaceService, MarketplaceBackupConfigBody, MarketplaceBackupView,
    MarketplaceCatalogItem, MarketplaceServiceDeleted, MarketplaceServiceView, ProvisionMarketplaceService,
    RestoreMarketplaceService,
};

use crate::args::MarketplaceCommand;
use crate::client::{Client, segment};
use crate::done::Done;

pub(crate) const BACKUP_SECRET_VARIABLE: &str = "WEFT_BACKUP_SECRET";

/// What `weft marketplace` did.
#[derive(Debug)]
pub(crate) enum MarketplaceDone {
    Catalog(Vec<MarketplaceCatalogItem>),
    Listed(Vec<MarketplaceServiceView>),
    Shown(MarketplaceServiceView),
    Provisioned(MarketplaceServiceView),
    Deleted(MarketplaceServiceDeleted),
    Linked(MarketplaceServiceView),
    Unlinked(MarketplaceServiceView),
    BackupConfigured(MarketplaceServiceView),
    BackupStarted(MarketplaceBackupView),
    Backups(Vec<MarketplaceBackupView>),
    Restoring(MarketplaceBackupView),
}

pub(crate) fn execute(
    client: &Client,
    command: MarketplaceCommand,
    env: &impl Fn(&str) -> Option<String>,
    input: &mut dyn BufRead,
) -> Result<Done, ApiError> {
    let path = |service: &str, rest: &str| format!("/v1/marketplace/services/{}{rest}", segment(service));
    let done = match command {
        MarketplaceCommand::Catalog => MarketplaceDone::Catalog(client.get("/v1/marketplace/catalog")?),
        MarketplaceCommand::List => MarketplaceDone::Listed(client.get("/v1/marketplace/services")?),
        MarketplaceCommand::Show { service } => MarketplaceDone::Shown(client.get(&path(&service, ""))?),
        MarketplaceCommand::Provision { template, name } => MarketplaceDone::Provisioned(
            client.post("/v1/marketplace/services", &ProvisionMarketplaceService { template, name })?,
        ),
        MarketplaceCommand::Delete { service } => {
            MarketplaceDone::Deleted(client.delete(&path(&service, ""))?)
        }
        MarketplaceCommand::Link { service, project, environment } => MarketplaceDone::Linked(
            client.post(&path(&service, "/links"), &LinkMarketplaceService { project, environment })?,
        ),
        MarketplaceCommand::Unlink { service, project, environment } => {
            let mut url = path(&service, &format!("/links/{}", segment(&project)));
            if let Some(environment) = environment {
                url.push_str(&format!("?environment={}", segment(&environment)));
            }
            MarketplaceDone::Unlinked(client.delete(&url)?)
        }
        MarketplaceCommand::BackupConfig(args) => {
            let secret = if args.secret_stdin || env(BACKUP_SECRET_VARIABLE).is_some() {
                crate::secret::password(env, BACKUP_SECRET_VARIABLE, input, "S3 secret")?
            } else {
                return Err(ApiError::new(
                    weft_contracts::ErrorCode::InvalidInput,
                    format!(
                        "no S3 secret: set {BACKUP_SECRET_VARIABLE}, or pass --secret-stdin and pipe it in \
                         (never on the command line)"
                    ),
                ));
            };
            MarketplaceDone::BackupConfigured(client.put(
                &path(&args.service, "/backup"),
                &MarketplaceBackupConfigBody {
                    endpoint: args.endpoint,
                    region: args.region,
                    bucket: args.bucket,
                    access_key: args.access_key,
                    secret,
                    prefix: args.prefix,
                    schedule: args.schedule,
                },
            )?)
        }
        MarketplaceCommand::Backup { service } => {
            MarketplaceDone::BackupStarted(client.post(&path(&service, "/backups"), &serde_json::json!({}))?)
        }
        MarketplaceCommand::Backups { service } => {
            MarketplaceDone::Backups(client.get(&path(&service, "/backups"))?)
        }
        MarketplaceCommand::Restore { service, backup } => MarketplaceDone::Restoring(
            client.post(&path(&service, "/restore"), &RestoreMarketplaceService { backup })?,
        ),
    };
    Ok(Done::Marketplace(done))
}

pub(crate) fn json(done: &MarketplaceDone) -> serde_json::Result<String> {
    match done {
        MarketplaceDone::Catalog(list) => serde_json::to_string_pretty(list),
        MarketplaceDone::Listed(list) => serde_json::to_string_pretty(list),
        MarketplaceDone::Shown(view)
        | MarketplaceDone::Provisioned(view)
        | MarketplaceDone::Linked(view)
        | MarketplaceDone::Unlinked(view)
        | MarketplaceDone::BackupConfigured(view) => serde_json::to_string_pretty(view),
        MarketplaceDone::Deleted(gone) => serde_json::to_string_pretty(gone),
        MarketplaceDone::BackupStarted(view) | MarketplaceDone::Restoring(view) => {
            serde_json::to_string_pretty(view)
        }
        MarketplaceDone::Backups(list) => serde_json::to_string_pretty(list),
    }
}

pub(crate) fn text(done: &MarketplaceDone) -> String {
    match done {
        MarketplaceDone::Catalog(list) if list.is_empty() => "No marketplace templates.".to_owned(),
        MarketplaceDone::Catalog(list) => list
            .iter()
            .map(|item| {
                let flag = if item.recommended { " (recommended)" } else { "" };
                format!("{} — {} [{}]{flag}: {}", item.id, item.name, item.status, item.summary)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        MarketplaceDone::Listed(list) if list.is_empty() => {
            "No marketplace services. Browse the catalog with `weft marketplace catalog` \
             (Self-Hosted Neon is Coming soon until Phase 2)."
                .to_owned()
        }
        MarketplaceDone::Listed(list) => list
            .iter()
            .map(|s| format!("{} ({}) — {} · {}", s.name, s.template, s.status, projects_of(s)))
            .collect::<Vec<_>>()
            .join("\n"),
        MarketplaceDone::Shown(view) | MarketplaceDone::Linked(view) | MarketplaceDone::Unlinked(view) => {
            format!(
                "{} ({}) is {}. Projects: {}. BYO-S3 backup: {}.",
                view.name,
                view.template,
                view.status,
                projects_of(view),
                if view.has_backup_config { "configured" } else { "not configured" }
            )
        }
        MarketplaceDone::Provisioned(view) => format!(
            "Provisioned {} from {}. Status: {}. Link a project with `weft marketplace link {} <project>`.",
            view.name, view.template, view.status, view.name
        ),
        MarketplaceDone::Deleted(gone) if gone.deleted => {
            format!("Deleted marketplace service {}.", gone.service)
        }
        MarketplaceDone::Deleted(gone) => {
            format!("The team has no marketplace service named {}.", gone.service)
        }
        MarketplaceDone::BackupConfigured(view) => {
            format!("Configured BYO-S3 backup for {}.", view.name)
        }
        MarketplaceDone::BackupStarted(view) => {
            format!("Started backup {} ({}).", view.id, view.status)
        }
        MarketplaceDone::Backups(list) if list.is_empty() => "No backups yet.".to_owned(),
        MarketplaceDone::Backups(list) => list
            .iter()
            .map(|b| format!("{} — {} · {}", b.id, b.status, b.object_key))
            .collect::<Vec<_>>()
            .join("\n"),
        MarketplaceDone::Restoring(view) => {
            format!("Restoring from backup {} (service now restoring).", view.id)
        }
    }
}

fn projects_of(view: &MarketplaceServiceView) -> String {
    if view.projects.is_empty() { "none".to_owned() } else { view.projects.join(", ") }
}
