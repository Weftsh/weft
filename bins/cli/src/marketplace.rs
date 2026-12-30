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
            .map(|s| format!("{} ({}) — {}{} · {}", s.name, s.template, s.status, on(s), projects_of(s)))
            .collect::<Vec<_>>()
            .join("\n"),
        MarketplaceDone::Shown(view) => format!(
            "{} ({}) is {}{}. Projects: {}. BYO-S3 backup: {}.{}{}",
            view.name,
            view.template,
            view.status,
            on(view),
            projects_of(view),
            if view.has_backup_config { format!("configured{}", to_bucket(view)) } else { "not configured".to_owned() },
            bucket_changed(view),
            view.detail.as_deref().map(|why| format!("\n{why}")).unwrap_or_default()
        ),
        MarketplaceDone::Linked(did) => rewired(did, ["Linked", "Would link"], "set in"),
        MarketplaceDone::Unlinked(did) => rewired(did, ["Unlinked", "Would unlink"], "taken out of"),
        MarketplaceDone::Provisioned(view) => format!(
            "Provisioned {} from {}{}. Status: {}. Link a project with `weft marketplace link {} <project>`.",
            view.name,
            view.template,
            on(view),
            view.status,
            view.name
        ),
        MarketplaceDone::Deleted(gone) => deleted(gone),
        MarketplaceDone::BackupConfigured(view) => {
            format!("Configured BYO-S3 backup for {}{}.", view.name, to_bucket(view))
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

/// That nothing is backed up any more, as the team has another bucket or none, and what to do about it.
fn bucket_changed(view: &MarketplaceServiceView) -> String {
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
mod tests {
    use super::*;

    fn shop_db() -> MarketplaceServiceView {
        MarketplaceServiceView {
            id: "svc_1".to_owned(),
            name: "shop-db".to_owned(),
            template: "neon".to_owned(),
            status: "running".to_owned(),
            server: Some("srv_1".to_owned()),
            server_silent_since: None,
            port: Some(5432),
            projects: vec!["shop".to_owned()],
            has_backup_config: false,
            backup_bucket: None,
            own_bucket: false,
            bucket_changed: false,
            backup_schedule: None,
            detail: None,
        }
    }

    #[test]
    fn a_service_that_is_stopped_says_why_on_a_line_of_its_own() {
        let shown = |status: &str, detail: Option<&str>| {
            let (status, detail) = (status.to_owned(), detail.map(str::to_owned));
            text(&MarketplaceDone::Shown(MarketplaceServiceView { status, detail, ..shop_db() }))
        };
        let stands = |status| {
            format!("shop-db (neon) is {status} on srv_1. Projects: shop. BYO-S3 backup: not configured.")
        };
        assert_eq!(shown("running", None), stands("running"));
        let why = "it was filling its server's disk, and was stopped";
        assert_eq!(shown("stopped", Some(why)), format!("{}\n{why}", stands("stopped")));
    }

    #[test]
    fn a_service_says_when_it_is_backed_up_and_that_the_teams_bucket_changed() {
        let shown = |bucket_changed, schedule: Option<&str>| {
            text(&MarketplaceDone::Shown(MarketplaceServiceView {
                has_backup_config: true,
                backup_bucket: Some("dumps".to_owned()),
                own_bucket: true,
                bucket_changed,
                backup_schedule: schedule.map(str::to_owned),
                ..shop_db()
            }))
        };
        let to = "BYO-S3 backup: configured, to the team's own bucket, dumps";
        assert!(shown(false, None).ends_with(&format!("{to}.")));
        assert!(shown(false, Some("0 4 * * *")).ends_with(&format!("{to}, on the schedule 0 4 * * *.")));
        let said = shown(true, Some("0 4 * * *"));
        assert!(said.contains("\nThe team's bucket changed, so nothing is backed up: "), "{said}");
        assert!(said.contains("backup-config shop-db --own-bucket --schedule '0 4 * * *'`"), "{said}");
        assert!(shown(true, None).contains("backup-config shop-db --own-bucket`"));
    }

    #[test]
    fn a_delete_without_a_backup_prints_what_is_lost() {
        let lost = "It has no complete backup, so all it holds is lost.";
        let said = |loses: Option<&str>, dry_run| {
            text(&MarketplaceDone::Deleted(MarketplaceServiceDeleted {
                service: "shop-db".to_owned(),
                deleted: true,
                last_backup: None,
                loses: loses.map(str::to_owned),
                projects: Vec::new(),
                dry_run,
                redeploys: Vec::new(),
                kept: Vec::new(),
            }))
        };
        assert_eq!(said(Some(lost), false), format!("Deleted marketplace service shop-db.\n{lost}"));
        assert_eq!(
            said(Some(lost), true),
            format!("Would delete marketplace service shop-db.\n{lost}\nNothing was changed.")
        );
        assert_eq!(said(None, false), "Deleted marketplace service shop-db.");
    }

    #[test]
    fn a_delete_that_waits_for_a_last_backup_says_where_it_goes_and_that_nothing_is_deleted_yet() {
        let said = |id: Option<&str>, dry_run| {
            text(&MarketplaceDone::Deleted(MarketplaceServiceDeleted {
                service: "shop-db".to_owned(),
                deleted: dry_run,
                last_backup: Some(MarketplaceLastBackup {
                    id: id.map(str::to_owned),
                    bucket: "dumps".to_owned(),
                    object: None,
                }),
                loses: None,
                projects: vec![MarketplaceLetGo {
                    project: "shop".to_owned(),
                    environments: vec!["production".to_owned()],
                }],
                dry_run,
                redeploys: Vec::new(),
                kept: Vec::new(),
            }))
        };
        let once = "It is deleted once that is complete, and stays if it fails.";
        let under_way = format!("Backing up shop-db to dumps first (bak_1). {once}");
        assert_eq!(said(Some("bak_1"), false), under_way);
        let rest = "Would delete marketplace service shop-db.\nshop: its variables taken out of production.\nNothing was \
                    changed.";
        assert_eq!(said(None, true), format!("Would back up shop-db to dumps first. {once}\n{rest}"));
        assert_eq!(said(Some("bak_1"), true), format!("{under_way}\n{rest}"));
    }
}
