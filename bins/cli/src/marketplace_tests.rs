//! What `weft marketplace` prints.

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
        backup_holds: None,
        address: None,
        newer_image: false,
        detail: None,
    }
}

/// The end of what is said of a service that has no backup.
fn until_one_is_made(name: &str) -> String {
    format!(
        "until `weft marketplace backup-config {name}` names a bucket and `weft marketplace backup {name}`, or a \
         schedule, makes a backup."
    )
}

#[test]
fn a_service_just_made_says_that_a_lost_server_takes_its_data_and_that_it_has_no_backup() {
    let made = |server: Option<&str>| {
        let server = server.map(str::to_owned);
        text(&MarketplaceDone::Provisioned(MarketplaceServiceView { server, ..shop_db() }))
    };
    let ends = |on: &str| {
        format!(
            "\nIts data is on {on} alone: if that server is lost, only its backups remain. It has none {}",
            until_one_is_made("shop-db")
        )
    };
    let said = made(Some("srv_1"));
    assert!(said.ends_with(&ends("srv_1")), "{said}");
    let said = made(None);
    assert!(said.ends_with(&ends("one server")), "{said}");
}

#[test]
fn only_a_service_with_no_bucket_says_that_nothing_of_it_is_backed_up() {
    let shown = |has_backup_config| {
        text(&MarketplaceDone::Shown(MarketplaceServiceView { has_backup_config, ..shop_db() }))
    };
    assert!(shown(false).contains("\nNothing of it is backed up until "), "{}", shown(false));
    assert!(!shown(true).contains("Nothing of it is backed up"), "{}", shown(true));
}

#[test]
fn a_service_that_is_stopped_says_why_on_a_line_of_its_own() {
    let shown = |status: &str, detail: Option<&str>| {
        let (status, detail) = (status.to_owned(), detail.map(str::to_owned));
        text(&MarketplaceDone::Shown(MarketplaceServiceView { status, detail, ..shop_db() }))
    };
    let stands = |status| {
        format!(
            "shop-db (neon) is {status} on srv_1. Projects: shop. BYO-S3 backup: not configured.\n\
             Nothing of it is backed up {}",
            until_one_is_made("shop-db")
        )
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

#[test]
fn a_service_with_an_address_prints_it_and_one_without_prints_what_it_always_did() {
    let agents = || MarketplaceServiceView {
        name: "agents".to_owned(),
        template: "opencode".to_owned(),
        projects: Vec::new(),
        address: Some("https://agents-k3vq9x2m.weft.cx".to_owned()),
        ..shop_db()
    };
    let said = |view| {
        [
            text(&MarketplaceDone::Provisioned(MarketplaceServiceView::clone(&view))),
            text(&MarketplaceDone::Shown(view.clone())),
            text(&MarketplaceDone::Listed(vec![view])),
        ]
    };
    let nothing = |name| format!("Nothing of it is backed up {}", until_one_is_made(name));
    let lost = |name| {
        let none = until_one_is_made(name);
        format!(
            "Its data is on srv_1 alone: if that server is lost, only its backups remain. It has none {none}"
        )
    };
    let stands = format!(
        "agents (opencode) is running on srv_1. Projects: none. BYO-S3 backup: not configured.\n{}",
        nothing("agents")
    );
    let at = "https://agents-k3vq9x2m.weft.cx";
    assert_eq!(
        said(agents()),
        [
            format!(
                "Provisioned agents from opencode on srv_1. Status: running. Its address: {at}\n{}",
                lost("agents")
            ),
            format!("{stands}\nIts address: {at}"),
            format!("agents (opencode) — running on srv_1 · none · {at}"),
        ]
    );
    let [_, shown, listed] = said(MarketplaceServiceView { newer_image: true, ..agents() });
    assert!(shown.ends_with("\nIts template has a newer image, which opens the data it has."), "{shown}");
    assert!(listed.ends_with(&format!("{at} · a newer image is there")), "{listed}");
    assert_eq!(
        said(shop_db()),
        [
            format!(
                "Provisioned shop-db from neon on srv_1. Status: running. Link a project with `weft marketplace link \
                 shop-db <project>`.\n{}",
                lost("shop-db")
            ),
            format!(
                "shop-db (neon) is running on srv_1. Projects: shop. BYO-S3 backup: not configured.\n{}",
                nothing("shop-db")
            ),
            "shop-db (neon) — running on srv_1 · shop".to_owned(),
        ]
    );
}

#[test]
fn setting_up_backups_prints_what_they_hold_where_the_template_says_it() {
    let configured = |holds: Option<&str>| {
        let backup_holds = holds.map(str::to_owned);
        text(&MarketplaceDone::BackupConfigured(MarketplaceServiceView { backup_holds, ..shop_db() }))
    };
    assert_eq!(configured(None), "Configured BYO-S3 backup for shop-db.");
    let holds = "A backup holds your provider keys.";
    assert_eq!(configured(Some(holds)), format!("Configured BYO-S3 backup for shop-db.\n{holds}"));
}
