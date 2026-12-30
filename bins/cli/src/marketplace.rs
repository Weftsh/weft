//! `weft marketplace` (decision 0214): curated services on the team's servers.

use std::io::BufRead;

use weft_contracts::{
    ApiError, LinkMarketplaceService, MarketplaceBackupConfigBody, MarketplaceBackupView,
    MarketplaceCatalogItem, MarketplaceLastBackup, MarketplaceLetGo, MarketplaceRewired,
    MarketplaceServiceDeleted, MarketplaceServiceView, ProvisionMarketplaceService,
    RestoreMarketplaceService,
};
use weft_domain::Timestamp;

use crate::args::MarketplaceCommand;
use crate::changes;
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
    Linked(MarketplaceRewired),
    Unlinked(MarketplaceRewired),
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
        MarketplaceCommand::Provision { template, name, server } => MarketplaceDone::Provisioned(
            client
                .post("/v1/marketplace/services", &ProvisionMarketplaceService { template, name, server })?,
        ),
        MarketplaceCommand::Delete { service, without_backup, dry_run, no_redeploy } => {
            // Only where it is said: a control plane from before refuses a word it does not know.
            let without_backup = if without_backup { "&without_backup=true" } else { "" };
            let query = format!("?dry_run={dry_run}&no_redeploy={no_redeploy}{without_backup}");
            MarketplaceDone::Deleted(client.delete(&path(&service, &query))?)
        }
        MarketplaceCommand::Link { service, project, environment, dry_run, no_redeploy } => {
            let link = LinkMarketplaceService { environment, dry_run, no_redeploy };
            MarketplaceDone::Linked(
                client.put(&path(&service, &format!("/links/{}", segment(&project))), &link)?,
            )
        }
        MarketplaceCommand::Unlink { service, project, environment, dry_run, no_redeploy } => {
            let environment =
                environment.map(|of| format!("&environment={}", segment(&of))).unwrap_or_default();
            let query = format!("?dry_run={dry_run}&no_redeploy={no_redeploy}{environment}");
            let url = path(&service, &format!("/links/{}{query}", segment(&project)));
            MarketplaceDone::Unlinked(client.delete(&url)?)
        }
        MarketplaceCommand::BackupConfig(args) => {
            let secret = if args.own_bucket {
                None
            } else if args.secret_stdin || env(BACKUP_SECRET_VARIABLE).is_some() {
                Some(crate::secret::password(env, BACKUP_SECRET_VARIABLE, input, "S3 secret")?)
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
                    own_bucket: args.own_bucket,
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
        | MarketplaceDone::BackupConfigured(view) => serde_json::to_string_pretty(view),
        MarketplaceDone::Linked(did) | MarketplaceDone::Unlinked(did) => serde_json::to_string_pretty(did),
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
            "No marketplace services. None can be provisioned yet: `weft marketplace catalog` lists what is coming."
                .to_owned()
        }
        MarketplaceDone::Listed(list) => list
            .iter()
            .map(|s| {
                let address = s.address.as_deref().map(|at| format!(" · {at}")).unwrap_or_default();
                let newer = if s.newer_image { " · a newer image is there" } else { "" };
                let projects = projects_of(s);
                format!("{} ({}) — {}{} · {projects}{address}{newer}", s.name, s.template, s.status, on(s))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        MarketplaceDone::Shown(view) => format!(
            "{} ({}) is {}{}. Projects: {}. BYO-S3 backup: {}.{}{}{}{}",
            view.name,
            view.template,
            view.status,
            on(view),
            projects_of(view),
            if view.has_backup_config { format!("configured{}", to_bucket(view)) } else { "not configured".to_owned() },
            not_backed_up(view),
            view.address.as_deref().map(|at| format!("\nIts address: {at}")).unwrap_or_default(),
            if view.newer_image { "\nIts template has a newer image, which opens the data it has." } else { "" },
            view.detail.as_deref().map(|why| format!("\n{why}")).unwrap_or_default()
        ),
        MarketplaceDone::Linked(did) => rewired(did, ["Linked", "Would link"], "set in"),
        MarketplaceDone::Unlinked(did) => rewired(did, ["Unlinked", "Would unlink"], "taken out of"),
        MarketplaceDone::Provisioned(view) => {
            let next = match &view.address {
                Some(at) => format!("Its address: {at}"),
                None => format!("Link a project with `weft marketplace link {} <project>`.", view.name),
            };
            let (name, template, status) = (&view.name, &view.template, &view.status);
            let kept = one_server(view);
            format!("Provisioned {name} from {template}{}. Status: {status}. {next}\n{kept}", on(view))
        }
        MarketplaceDone::Deleted(gone) => deleted(gone),
        MarketplaceDone::BackupConfigured(view) => {
            let holds = view.backup_holds.as_deref().map(|holds| format!("\n{holds}")).unwrap_or_default();
            format!("Configured BYO-S3 backup for {}{}.{holds}", view.name, to_bucket(view))
        }
        MarketplaceDone::BackupStarted(view) => {
            format!("Started backup {} ({}).", view.id, view.status)
        }
        MarketplaceDone::Backups(list) if list.is_empty() => "No backups yet.".to_owned(),
        MarketplaceDone::Backups(list) => list
            .iter()
            .map(|b| {
                let why = b.detail.as_deref().map(|why| format!(": {why}")).unwrap_or_default();
                format!(
                    "{} — {} · of {} · {}/{}{why}",
                    b.id, b.status, b.service_name, b.bucket, b.object_key
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        MarketplaceDone::Restoring(view) => {
            format!("Restoring from backup {} (service now restoring).", view.id)
        }
    }
}

/// What a delete did or would do, or that the service is backed up first and still there.
fn deleted(gone: &MarketplaceServiceDeleted) -> String {
    let first = gone.last_backup.as_ref().map(|first| backing_up_first(&gone.service, first));
    match first {
        Some(first) if !gone.dry_run => return first,
        None if !gone.deleted => {
            return format!("The team has no marketplace service named {}.", gone.service);
        }
        _ => {}
    }
    let did = if gone.dry_run { "Would delete" } else { "Deleted" };
    let mut lines: Vec<_> = first.into_iter().collect();
    lines.push(format!("{did} marketplace service {}.", gone.service));
    lines.extend(gone.loses.clone());
    let taken = |left: &MarketplaceLetGo| {
        format!("{}: its variables taken out of {}.", left.project, left.environments.join(" and "))
    };
    lines.extend(gone.projects.iter().map(taken));
    lines.extend(changes::deploying_again(&gone.redeploys, gone.dry_run));
    lines.extend(gone.kept.iter().cloned());
    said(lines, gone.dry_run)
}

/// `Backing up shop-db to dumps first (bak_1). It is deleted once that is complete, and stays if it fails.`
fn backing_up_first(service: &str, first: &MarketplaceLastBackup) -> String {
    let bucket = &first.bucket;
    // A dry run begins none, so one with an id is under way.
    let (how, id) = match &first.id {
        Some(id) => ("Backing up", format!(" ({id})")),
        None => ("Would back up", String::new()),
    };
    format!(
        "{how} {service} to {bucket} first{id}. It is deleted once that is complete, and stays if it fails."
    )
}

/// `Linked shop-db and shop: its variables set in production.`, then what is deployed again to take them.
fn rewired(did: &MarketplaceRewired, [done, would]: [&str; 2], where_to: &str) -> String {
    let verb = if did.dry_run { would } else { done };
    let variables = match did.environments.join(" and ").as_str() {
        "" => "no variable changed".to_owned(),
        environments => format!("its variables {where_to} {environments}"),
    };
    let mut lines = vec![format!("{verb} {} and {}: {variables}.", did.service.name, did.project)];
    lines.extend(changes::deploying_again(&did.redeploys, did.dry_run));
    lines.extend(did.kept.iter().cloned());
    if !did.dry_run && !did.environments.is_empty() && lines.len() == 1 {
        lines.push("It applies from the next deploy.".to_owned());
    }
    said(lines, did.dry_run)
}

fn said(mut lines: Vec<String>, dry_run: bool) -> String {
    if dry_run {
        lines.push("Nothing was changed.".to_owned());
    }
    lines.join("\n")
}

/// ` on srv_1`, and since when nothing is known of the service while that server is offline.
fn on(view: &MarketplaceServiceView) -> String {
    let Some(server) = &view.server else { return String::new() };
    let silent = view.server_silent_since.map(|at| {
        let at = Timestamp::from_millis(at).to_the_minute();
        format!(" (offline: nothing is known of it since {at})")
    });
    format!(" on {server}{}", silent.unwrap_or_default())
}

/// `, to dumps`, or `, to the team's own bucket, dumps, on the schedule 0 4 * * *`.
fn to_bucket(view: &MarketplaceServiceView) -> String {
    let whose = if view.own_bucket { "the team's own bucket, " } else { "" };
    let to = view.backup_bucket.as_deref().map(|bucket| format!(", to {whose}{bucket}"));
    let at = view.backup_schedule.as_deref().map(|at| format!(", on the schedule {at}"));
    [to, at].into_iter().flatten().collect()
}

/// What losing its server means for a service just made, which has no backup yet.
fn one_server(view: &MarketplaceServiceView) -> String {
    let server = view.server.as_deref().unwrap_or("one server");
    format!(
        "Its data is on {server} alone: if that server is lost, only its backups remain. It has none {}",
        until_one_is_made(view)
    )
}

/// What a first backup takes: naming a bucket makes none by itself.
fn until_one_is_made(view: &MarketplaceServiceView) -> String {
    let name = &view.name;
    format!(
        "until `weft marketplace backup-config {name}` names a bucket and `weft marketplace backup {name}`, or a \
         schedule, makes a backup."
    )
}

/// That nothing is backed up, as it has no bucket, or the team has another or none by now, and what to do about it.
fn not_backed_up(view: &MarketplaceServiceView) -> String {
    if !view.has_backup_config {
        return format!("\nNothing of it is backed up {}", until_one_is_made(view));
    }
    if !view.bucket_changed {
        return String::new();
    }
    let at = view.backup_schedule.as_deref().map(|at| format!(" --schedule '{at}'")).unwrap_or_default();
    format!(
        "\nThe team's bucket changed, so nothing is backed up: \
         `weft marketplace backup-config {} --own-bucket{at}` points it at the one the team has now.",
        view.name
    )
}

fn projects_of(view: &MarketplaceServiceView) -> String {
    if view.projects.is_empty() { "none".to_owned() } else { view.projects.join(", ") }
}

#[cfg(test)]
#[path = "marketplace_tests.rs"]
mod tests;
