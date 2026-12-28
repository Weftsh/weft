//! What the autoscaler does while the team's bucket has the builds of some of its apps from folders and not of others
//! (decision 0071; issue #1654): it goes on with what it can do in the same look, and says nothing of the rest. Which app comes
//! first by the pool alone is always one whose build is not there.

use weft_domain::kept::KeptObject;

use super::*;
use crate::only_builds::{KeptBuilds, Says};

/// A bucket that holds the builds of `apps`, and says `else_says` of any other.
#[derive(Debug)]
struct Of {
    apps: &'static [&'static str],
    else_says: InBucket,
}

impl KeptBuilds for Of {
    fn hold<'a>(&'a self, builds: &'a [KeptObject]) -> Says<'a> {
        let is_held = |build: &KeptObject| self.apps.iter().any(|app| build.project() == &prj(app));
        let says = |build| if is_held(build) { InBucket::Held } else { self.else_says };
        Box::pin(std::future::ready(builds.iter().map(says).collect()))
    }
}

/// Buckets that hold the builds of `apps` alone: whether one that has not answered has the others is not guessed at.
fn only(apps: &'static [&'static str]) -> [Of; 2] {
    [InBucket::NotYet, InBucket::Unknown].map(|else_says| Of { apps, else_says })
}

impl World {
    fn looks_in(&self, bucket: &Of) -> Option<String> {
        let autoscaling = Autoscaling { bucket: BUCKET, kept: bucket, ..self.autoscaling() };
        let mut looked = block_on(autoscaling.tick(|_| Some(&self.cloud), &test_release())).unwrap();
        assert!(looked.wrote.len() <= 1 && looked.failed.is_empty(), "{looked:?}");
        looked.wrote.pop().map(|entry| entry.what)
    }

    fn does_nothing(&self, bucket: &Of) {
        assert_eq!([self.looks_in(bucket), self.looks_in(bucket)], [None, None], "{bucket:?}");
        assert!(block_on(self.servers.moving()).unwrap().is_empty());
        assert!(block_on(self.servers.spreads()).unwrap().is_empty());
    }
}

#[test]
fn moves_the_next_app_off_a_busy_server() {
    for bucket in only(&["blog"]) {
        let said = busy(None).looks_in(&bucket);
        assert_eq!(said.as_deref(), Some("moving blog's production from srv_own to srv_two"), "{bucket:?}");
    }
}

#[test]
fn evens_servers_out_with_the_next_app() {
    for bucket in only(&["docs"]) {
        let world = World::new(1024, "2", ScalingMode::On);
        world.calling("srv_own", 1024);
        world.serving("blog", "srv_own", None);
        world.serving("docs", "srv_own", None);
        world.calling("srv_z", 4096);
        let said = world.looks_in(&bucket);
        assert_eq!(said.as_deref(), Some("moving docs's production from srv_own to srv_z"), "{bucket:?}");
    }
}

#[test]
fn spreads_the_next_production_with_a_cloud_or_without() {
    for (cloud, bucket) in [true, false].into_iter().flat_map(|cloud| only(&["blog"]).map(|b| (cloud, b))) {
        let world = busy(None);
        world.takes_spreads("srv_own");
        world.takes_spreads("srv_two");
        if !cloud {
            block_on(world.autoscaling().cloud().disconnect(CloudKind::Hetzner)).unwrap();
        }
        let said = world.looks_in(&bucket);
        let spreads = "spreading blog's production from srv_own to srv_two";
        assert_eq!(said.as_deref(), Some(spreads), "cloud: {cloud}, {bucket:?}");
    }
}

#[test]
fn removes_the_next_quiet_server() {
    for bucket in only(&["blog"]) {
        let world = World::new(8192, "3", ScalingMode::On);
        let made = made_with(&world, "shop", None);
        let other = made_with(&world, "blog", None);
        assert!(made < other, "they set as much aside, so the first by its id would go");
        let drained = world.looks_in(&bucket).unwrap();
        assert!(drained.starts_with(&format!("draining {other} to remove it")), "{bucket:?}: {drained}");
        assert_eq!(world.standing(&made), Standing::Active);
    }
}

/// A server added for it would stay empty, be removed, and be added again; and at the limit there is no lack of one.
#[test]
fn neither_adds_a_server_nor_lacks_one_for_a_busy_server_whose_apps_cannot_go_yet() {
    for (most, bucket) in ["3", "1"].into_iter().flat_map(|most| only(&[]).map(|bucket| (most, bucket))) {
        let world = World::new(4096, most, ScalingMode::On);
        world.clock.advance(Duration::from_secs(45));
        // Made by Weft, as the limit counts only those.
        let made = world.made_and_called_in(4096).id;
        let busy = made.as_str();
        world.calls_in(busy, 2);
        world.serving("shop", busy, None);
        world.serving("blog", busy, None);
        world.used(&prj("shop"), busy, 60);
        world.used(&prj("blog"), busy, 30);
        let (own, is, to) = (id("srv_own"), Standing::Active, Standing::Draining);
        let drains = world.servers.stand(&own, is, to, true);
        assert!(block_on(drains).unwrap());
        world.does_nothing(&bucket);
        assert_eq!(world.machines(), 1);
        // One of them can go: a server is worth adding, or its lack worth telling.
        let said = world.looks_in(&Of { apps: &["blog"], else_says: InBucket::NotYet }).unwrap();
        let expected = if most == "3" { "added srv_" } else { "held at the limit" };
        assert!(said.starts_with(expected), "at most {most}: {said}");
    }
}

#[path = "autoscaling_holds_with_builds_on_their_way_tests.rs"]
mod holds;
