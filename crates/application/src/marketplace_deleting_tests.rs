//! Which services a plain delete leaves alone, what it says of each, and what whoever deletes one all the same is told.

use std::time::Duration;

use weft_domain::marketplace::{
    MarketplaceName, MarketplaceService, ServiceChange, TemplateId, WORK_LASTS, WorkEnd, catalog_entry,
};
use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::MarketplaceStore;
use weft_testkit::block_on;

use super::super::{Deleted, MarketplaceError};
use super::backups::{back_up, bucket, found, work_of, world};
use super::{World, team};

const ALL: &str = "It has no complete backup, so all it holds is lost.";
const FROM_THE_FIRST: &str =
    "What was written since its newest complete backup, begun 1970-01-01 00:00 UTC, is lost.";

fn delete(
    world: &World,
    name: &str,
    without_backup: bool,
    dry_run: bool,
) -> Result<Option<Deleted>, MarketplaceError> {
    block_on(world.marketplace().delete(&team(), name, without_backup, dry_run))
}

fn change(world: &World, name: &str, to: ServiceChange) {
    let (service, srv_1) = (found(world, name).id, ServerId::parse("srv_1").unwrap());
    block_on(world.services.change(&team(), &service, &srv_1, to)).unwrap().unwrap();
}

/// A service of `template` as provisioning leaves it.
fn provisioned(world: &World, template: &str, name: &str) -> MarketplaceService {
    let entry = catalog_entry(&TemplateId::parse(template).unwrap()).unwrap();
    let (name, srv_1) = (MarketplaceName::parse(name).unwrap(), ServerId::parse("srv_1").unwrap());
    let begun = world.marketplace().begun(&team(), entry, name).unwrap();
    let begun = MarketplaceService { server: Some(srv_1), ..begun };
    block_on(world.services.create(begun.clone())).unwrap();
    begun
}

fn restore(world: &World) {
    let backup = back_up(world, "shop-db").id;
    block_on(world.marketplace().restore(&team(), "shop-db", backup.as_str())).unwrap();
}

fn failed_restore(world: &World) {
    restore(world);
    let end = WorkEnd::Failed("no space".to_owned());
    block_on(world.marketplace().work_ended(&team(), "shop-db", &work_of(world, "shop-db"), end)).unwrap();
}

type Case = (fn() -> World, &'static str, &'static str);

/// Each way a service that ran cannot be backed up, why that is and what to do, and what is lost.
const CANNOT: [Case; 8] = [
    (
        || {
            let world = World::new();
            provisioned(&world, "gotenberg", "shop-db");
            change(&world, "shop-db", ServiceChange::Started { port: 3000 });
            world
        },
        "Weft takes no backups of its app",
        ALL,
    ),
    (
        || {
            let world = World::new();
            let mut gone = provisioned(&world, "neon", "other");
            gone.name = MarketplaceName::parse("shop-db").unwrap();
            gone.id = weft_domain::ServiceId::parse("svc_gone").unwrap();
            gone.template = TemplateId::parse("no-longer-listed").unwrap();
            block_on(world.services.create(gone)).unwrap();
            change(&world, "shop-db", ServiceChange::Started { port: 3000 });
            world
        },
        "Weft takes no backups of its app",
        ALL,
    ),
    (
        || {
            let world = World::new();
            world.seed_neon_service("shop-db");
            world
        },
        "it has no bucket for its backups. Give it one with `weft marketplace backup-config`",
        ALL,
    ),
    (
        || {
            let world = world();
            block_on(world.marketplace().backup(&team(), "shop-db")).unwrap();
            world
        },
        "it is being backed up. Wait until that ends",
        ALL,
    ),
    (
        || {
            let world = world();
            restore(&world);
            world
        },
        "it is being restored. Wait until that ends",
        FROM_THE_FIRST,
    ),
    (
        || {
            let world = world();
            back_up(&world, "shop-db");
            change(&world, "shop-db", ServiceChange::Stopped("it ended".to_owned()));
            world
        },
        "it is stopped. Wait until it runs",
        FROM_THE_FIRST,
    ),
    (
        || {
            let world = world();
            failed_restore(&world);
            world
        },
        "it failed. Restore a backup into it first",
        FROM_THE_FIRST,
    ),
    // The first that fits: without a bucket, running again would be no help.
    (
        || {
            let world = World::new();
            world.seed_neon_service("shop-db");
            change(&world, "shop-db", ServiceChange::Stopped("it ended".to_owned()));
            world
        },
        "it has no bucket for its backups. Give it one with `weft marketplace backup-config`",
        ALL,
    ),
];

#[test]
fn a_service_that_cannot_be_backed_up_is_deleted_only_when_somebody_says_so() {
    for (stands, why, lost) in CANNOT {
        let world = stands();
        let before = found(&world, "shop-db");
        for dry_run in [true, false] {
            let refused = delete(&world, "shop-db", false, dry_run).unwrap_err().to_string();
            assert_eq!(
                refused,
                format!(
                    "shop-db is not deleted, as it cannot be backed up first: {why}. To delete it all the same: \
                     `weft marketplace delete shop-db --without-backup`. {lost}"
                )
            );
            assert_eq!(found(&world, "shop-db"), before, "{why}");
        }
        for dry_run in [true, false] {
            assert_eq!(found(&world, "shop-db"), before, "{why}");
            let gone = delete(&world, "shop-db", true, dry_run).unwrap().unwrap();
            assert_eq!(gone.loses.map(|lost| lost.to_string()).as_deref(), Some(lost), "{why}");
        }
        assert_eq!(delete(&world, "shop-db", false, false), Ok(None), "it is gone: {why}");
    }
}

/// Read too widely, "never ran" would delete a database without a word.
#[test]
fn a_service_that_never_ran_is_deleted_without_a_word() {
    for failed in [false, true] {
        for without_backup in [false, true] {
            let world = World::new();
            provisioned(&world, "neon", "shop-db");
            if failed {
                change(&world, "shop-db", ServiceChange::Failed("its image is gone".to_owned()));
            }
            for dry_run in [true, false] {
                let gone = delete(&world, "shop-db", without_backup, dry_run).unwrap().unwrap();
                assert_eq!(gone, Deleted { projects: Vec::new(), loses: None });
            }
            assert_eq!(delete(&world, "shop-db", false, false), Ok(None));
        }
    }
}

/// A restore into it would end in a service that runs without a port, which failed again would pass for one that never ran.
#[test]
fn nothing_is_restored_into_a_service_that_never_ran_nor_is_it_said_to_be_the_way_on() {
    let world = world();
    let backup = back_up(&world, "shop-db").id;
    delete(&world, "shop-db", true, false).unwrap().unwrap();
    provisioned(&world, "neon", "shop-db");
    change(&world, "shop-db", ServiceChange::Failed("its image is gone".to_owned()));
    let m = world.marketplace();
    block_on(m.configure_backup(&world.buckets, &team(), "shop-db", bucket("backups"))).unwrap();
    world.seed_shop();
    let never = "shop-db never ran: delete it with `weft marketplace delete shop-db`, and provision it again";
    let refused = [
        block_on(m.restore(&team(), "shop-db", backup.as_str())).unwrap_err(),
        block_on(m.backup(&team(), "shop-db")).unwrap_err(),
        block_on(m.link(&team(), "shop-db", "shop", None, false)).unwrap_err(),
    ];
    assert_eq!(refused.map(|error| error.to_string()), [never; 3]);
    assert!(delete(&world, "shop-db", false, false).unwrap().is_some());
}

#[test]
fn a_service_that_runs_and_has_a_bucket_is_deleted_and_says_what_is_lost_only_where_asked() {
    for (without_backup, loses) in [(false, None), (true, Some(ALL.to_owned()))] {
        let world = world();
        let gone = delete(&world, "shop-db", without_backup, false).unwrap().unwrap();
        assert_eq!(gone.loses.map(|lost| lost.to_string()), loses);
    }
    // A backup whose server said nothing more is over, and stands in the way no longer.
    let world = world();
    block_on(world.marketplace().backup(&team(), "shop-db")).unwrap();
    assert!(delete(&world, "shop-db", false, false).is_err());
    world.clock.advance(WORK_LASTS);
    assert!(delete(&world, "shop-db", false, false).unwrap().is_some());
}

#[test]
fn what_is_lost_counts_from_when_its_own_newest_complete_backup_began() {
    let world = world();
    world.seed_neon_service("other");
    let m = world.marketplace();
    block_on(m.configure_backup(&world.buckets, &team(), "other", bucket("backups"))).unwrap();
    let loses = || delete(&world, "other", true, true).unwrap().unwrap().loses.unwrap().to_string();
    let at = |millis| {
        world.clock.advance(Timestamp::from_millis(millis).since(weft_ports::Clock::now(&world.clock)));
    };
    // The backup a deleted service left is offered to this one, and is none of what this one holds.
    back_up(&world, "shop-db");
    delete(&world, "shop-db", false, false).unwrap().unwrap();
    assert_eq!(block_on(m.list_backups(&team(), "other")).unwrap().len(), 1);
    assert_eq!(loses(), ALL);

    // 2026-12-28 03:00:30, and it takes ten minutes: what is written meanwhile may not be in it.
    let begun = 1_798_426_830_000;
    let said = "What was written since its newest complete backup, begun 2026-12-28 03:00 UTC, is lost.";
    at(begun - 86_400_000);
    back_up(&world, "other");
    at(begun);
    block_on(m.backup(&team(), "other")).unwrap();
    assert!(loses().contains("begun 2026-12-27 03:00 UTC"), "one in hand is not complete: {}", loses());
    world.clock.advance(Duration::from_secs(600));
    let dumped = super::backups::dumped();
    block_on(m.work_ended(&team(), "other", &work_of(&world, "other"), dumped)).unwrap().unwrap();
    assert_eq!(loses(), said);

    at(begun + 86_400_000);
    block_on(m.backup(&team(), "other")).unwrap();
    let failed = WorkEnd::Failed("no space".to_owned());
    block_on(m.work_ended(&team(), "other", &work_of(&world, "other"), failed)).unwrap().unwrap();
    assert_eq!(loses(), said, "one that failed holds nothing");
}

#[test]
fn a_service_there_is_not_and_one_of_another_team_answer_the_same() {
    let world = world();
    let theirs = TeamId::parse("team_b").unwrap();
    for without_backup in [false, true] {
        for dry_run in [false, true] {
            assert_eq!(delete(&world, "nobody", without_backup, dry_run), Ok(None));
            let m = world.marketplace();
            assert_eq!(block_on(m.delete(&theirs, "shop-db", without_backup, dry_run)), Ok(None));
        }
    }
    found(&world, "shop-db");
}
