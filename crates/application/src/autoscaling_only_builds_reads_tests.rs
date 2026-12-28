//! What a pass read once for every team of what apps did, and of which have their only build where they run (decision
//! 1240): it is for choosing alone, and no look goes by it once it is old.

use std::slice::from_ref;

use weft_adapter_fakes::MemoryStorage;
use weft_domain::{Revision, RevisionStatus};
use weft_ports::{DeploymentStore, StorageStore};
use weft_testkit::deployment_store::revision;
use weft_testkit::storage_store::connection;

use super::*;
use crate::autoscale_reads::{OLD_AFTER, PoolRows};

/// Just short of `OLD_AFTER`.
const FRESH: Duration = Duration::from_millis(4_999);

const MOVES_SHOP: &str = "moving shop's production from srv_own to srv_two";
const MOVES_BLOG: &str = "moving blog's production from srv_own to srv_two";

impl World {
    /// All that a pass over this team and `team_other` reads, this one with a bucket or without.
    async fn read_all(&self, teams: &[TeamId], bucket: bool) -> Result<PoolRows, AutoscaleError> {
        let storage = MemoryStorage::default();
        if bucket {
            storage.connect(connection(self.team.as_str(), "acme-weft", None)).await.unwrap();
        }
        let rows = self.read_with_edges(teams).await?.with_buckets(&storage, teams).await;
        let stores = (&self.metrics, &self.deployments);
        rows.with_loads_and_only_builds(stores, &ScalingPolicy::default(), &self.clock, teams).await
    }

    fn a_pass_reads(&self, bucket: bool) -> PoolRows {
        let teams = [TeamId::parse("team_other").unwrap(), self.team.clone()];
        block_on(self.read_all(&teams, bucket)).unwrap()
    }

    /// `project`'s newest deployment is of a commit.
    fn commit_deployed(&self, project: &str) {
        let made = revision(&format!("rev_commit_{project}"), project, RevisionStatus::Ready, 8);
        let made = Revision { commit: COMMIT.map(str::to_owned), ..made };
        block_on(self.deployments.add_revision(made)).unwrap();
    }

    /// One look, by `rows` or by what it reads again: what it wrote.
    fn looks_by(&self, rows: &PoolRows, bucket: bool) -> Option<String> {
        let again = || self.read_all(from_ref(&self.team), bucket);
        let kept = held_where(Some(bucket));
        let autoscaling = Autoscaling { kept: &kept, ..self.autoscaling() };
        let looked = block_on(autoscaling.tick_on(rows, again, |_| Some(&self.cloud), &test_release()));
        let mut looked = looked.unwrap();
        assert!(looked.wrote.len() <= 1 && looked.failed.is_empty(), "{looked:?}");
        looked.wrote.pop().map(|entry| entry.what)
    }
}

/// `specs/tla/Autoscaler.tla`, `must-fail-only`: shop was of a commit as the pass read.
#[test]
fn moves_no_app_deployed_from_a_folder_after_the_pass_read() {
    for folder in [false, true] {
        let world = busy(COMMIT);
        world.folder_deployed("prj_blog");
        world.commit_deployed("prj_shop");
        let rows = world.a_pass_reads(false);
        if folder {
            world.folder_deployed("prj_shop");
        }
        let expected = (!folder).then(|| MOVES_SHOP.to_owned());
        assert_eq!(world.looks_by(&rows, false), expected, "from a folder since: {folder}");
        assert_eq!(block_on(world.servers.moving()).unwrap().len(), usize::from(!folder));
    }
}

#[test]
fn a_look_goes_by_the_only_builds_a_pass_read_until_they_are_five_seconds_old() {
    for (passed, said) in [(FRESH, MOVES_BLOG), (OLD_AFTER, MOVES_SHOP)] {
        let world = busy(COMMIT);
        let rows = world.a_pass_reads(false);
        // shop came from a folder, and its newest deployment is now of a commit.
        world.commit_deployed("prj_shop");
        world.clock.advance(passed);
        assert_eq!(world.looks_by(&rows, false).as_deref(), Some(said), "after {passed:?}");
    }
}

#[test]
fn a_look_goes_by_the_minutes_a_pass_read_until_they_are_five_seconds_old() {
    for (passed, said) in [(FRESH, None), (OLD_AFTER, Some(MOVES_SHOP))] {
        let world = busy(COMMIT);
        for name in ["shop", "blog"] {
            world.metrics.forget_project(&prj(name));
        }
        let rows = world.a_pass_reads(true);
        world.used(&prj("shop"), "srv_own", 60);
        world.used(&prj("blog"), "srv_own", 30);
        world.clock.advance(passed);
        assert_eq!(world.looks_by(&rows, true).as_deref(), said, "after {passed:?}");
    }
}

/// Another minute became whole between the pass's read and the look. Weighed as of the look, it had no row, and a server
/// kept busy through all the others read as one that had just gone idle.
#[test]
fn a_minute_that_ends_after_the_pass_read_is_not_taken_for_an_idle_one() {
    let world = World::new(4096, "3", ScalingMode::On);
    for name in ["shop", "blog"] {
        world.serving(name, "srv_own", COMMIT);
    }
    // Up to the minute that began at 900 s: the next is whole at 1,020 s, and read from 1,050 s on.
    world.used(&prj("shop"), "srv_own", 60);
    world.used(&prj("blog"), "srv_own", 30);
    world.clock.advance(Duration::from_secs(47));
    world.calls_in("srv_own", 2);
    world.calls_in("srv_two", 2);
    let rows = world.a_pass_reads(true);
    world.clock.advance(FRESH);
    assert_eq!(world.looks_by(&rows, true).as_deref(), Some(MOVES_SHOP));
}

/// shop's production serves a preview that was promoted, and its previews are placed as well. Each of its deployments was
/// read to know that, however many there were. Only the booking reads those of the one app it moves.
#[test]
fn a_promoted_previews_minutes_are_productions_and_no_other_deployment_is_read() {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    world.calls_in("srv_two", 2);
    let [shop, blog] = ["shop", "blog"].map(|name| world.running(name, "srv_own"));
    world.promoted(&shop, "srv_two");
    world.used(&shop, "srv_own", 60);
    world.used(&blog, "srv_own", 30);
    let before = world.deployments.times_read();
    let rows = world.a_pass_reads(true);
    assert_eq!(world.deployments.times_read(), before, "all that a project ever deployed was read");
    assert_eq!(world.looks_by(&rows, true).as_deref(), Some(MOVES_SHOP));
    let read = world.deployments.times_read() - before;
    assert_eq!(read, 2, "shop's alone: to ask for its build, and as its move is booked");
}
