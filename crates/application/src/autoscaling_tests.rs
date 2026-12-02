use std::time::Duration;

use weft_adapter_fakes::{
    FakeCloud, ManualClock, MemoryActivity, MemoryClouds, MemoryJobs, MemoryServers, SequentialIds,
    TestSealer,
};
use weft_domain::{CloudKind, JobId, JobKind, Lease, RepoRef, RevisionId, ServerId};
use weft_testkit::block_on;

use super::*;

const RELEASE: Release<'static> = Release {
    control_plane: "https://cp.example.com",
    agent_token: "an-agent-token-of-at-least-thirty-two-chars",
    releases: "https://github.com/weftsh/weft/releases/download",
    version: "0.1.0",
};

struct World {
    servers: MemoryServers,
    clouds: MemoryClouds,
    jobs: MemoryJobs,
    activity: MemoryActivity,
    sealer: TestSealer,
    ids: SequentialIds,
    clock: ManualClock,
    cloud: FakeCloud,
}

impl World {
    /// A team's own server of `memory_mb`, and a Hetzner account Weft may make `limit` servers in.
    fn new(memory_mb: u64, limit: &str, mode: ScalingMode) -> Self {
        let world = Self {
            servers: MemoryServers::default(),
            clouds: MemoryClouds::default(),
            jobs: MemoryJobs::default(),
            activity: MemoryActivity::default(),
            sealer: TestSealer::default(),
            ids: SequentialIds::default(),
            clock: ManualClock::at(1_000_000),
            cloud: FakeCloud::for_token("provider-token"),
        };
        block_on(world.servers.seen(&id("srv_own"), "0.1.0", Some(memory_mb), world.clock.now())).unwrap();
        let clouds =
            Clouds { store: &world.clouds, sealer: &world.sealer, ids: &world.ids, clock: &world.clock };
        block_on(clouds.connect(&world.cloud, CloudKind::Hetzner, "fra1", limit, "provider-token")).unwrap();
        block_on(clouds.set_scaling(CloudKind::Hetzner, mode)).unwrap();
        world
    }

    fn autoscaling(
        &self,
    ) -> Autoscaling<
        '_,
        MemoryServers,
        MemoryClouds,
        MemoryJobs,
        MemoryActivity,
        TestSealer,
        SequentialIds,
        ManualClock,
    > {
        Autoscaling {
            servers: &self.servers,
            clouds: &self.clouds,
            jobs: &self.jobs,
            activity: &self.activity,
            sealer: &self.sealer,
            ids: &self.ids,
            clock: &self.clock,
            policy: ScalingPolicy::default(),
            production_branch: "main",
        }
    }

    fn tick(&self) -> Option<Activity> {
        block_on(self.autoscaling().tick(|_| Some(&self.cloud), &RELEASE)).unwrap()
    }

    /// An app placed on the team's server, setting aside `memory_mb` there.
    fn place(&self, project: &str, memory_mb: u64) {
        let placement = Placement {
            project: ProjectId::parse(project).unwrap(),
            environment: EnvTarget::Production,
            server: id("srv_own"),
            memory_mb,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
    }

    fn machines(&self) -> usize {
        block_on(self.cloud.list("provider-token", "weft")).unwrap().len()
    }
}

fn id(text: &str) -> ServerId {
    ServerId::parse(text).unwrap()
}

#[test]
fn adds_a_server_when_apps_set_aside_most_of_the_memory_and_says_why() {
    let world = World::new(1024, "2", ScalingMode::On);
    world.place("prj_1", 512);
    assert_eq!(world.tick(), None, "half of it is set aside: steady");
    world.place("prj_2", 400);
    let entry = world.tick().expect("it acts");
    assert!(
        entry.done && entry.what.starts_with("added srv_") && entry.what.ends_with(" in hetzner"),
        "{entry:?}"
    );
    assert_eq!(entry.why, "apps set aside 912 of 1024 MB on active servers (89%), above 80%");
    assert_eq!(world.machines(), 1);
    assert_eq!(world.tick(), None, "the new server is booting: nothing more until it calls in");
    assert_eq!(world.machines(), 1);
}

#[test]
fn in_a_dry_run_only_says_what_it_would_do_and_says_it_once() {
    let world = World::new(1024, "2", ScalingMode::DryRun);
    world.place("prj_1", 1000);
    let entry = world.tick().expect("it says");
    assert_eq!((entry.what.as_str(), entry.done), ("would add a server in hetzner", false));
    assert_eq!(world.machines(), 0);
    assert_eq!(world.tick(), None, "the same again is not written twice");
    assert_eq!(block_on(world.activity.recent(10)).unwrap().len(), 1);
}

#[test]
fn holds_at_the_accounts_limit_and_says_so_once() {
    let world = World::new(1024, "1", ScalingMode::On);
    world.place("prj_1", 1000);
    assert!(world.tick().unwrap().done);
    // Past the cooldown, the new server has called in, with no room either; the team's own calls on.
    world.clock.advance(Duration::from_secs(600));
    let made = block_on(world.clouds.servers()).unwrap().remove(0);
    block_on(world.servers.seen(&made.id, "0.1.0", Some(512), world.clock.now())).unwrap();
    block_on(world.servers.seen(&id("srv_own"), "0.1.0", Some(1024), world.clock.now())).unwrap();
    world.place("prj_2", 900);
    let held = world.tick().expect("it says it is held");
    assert_eq!((held.what.as_str(), held.done), ("held at the limit of 1 servers in hetzner", false));
    assert!(held.why.ends_with("at the limit of 2 servers"), "{}", held.why);
    assert_eq!(world.tick(), None);
    assert_eq!(world.machines(), 1);
}

#[test]
fn adds_a_server_for_an_app_that_fits_nowhere() {
    let world = World::new(200, "2", ScalingMode::On);
    let job = Job {
        id: JobId::parse("job_1").unwrap(),
        kind: JobKind::Build {
            project: ProjectId::parse("prj_1").unwrap(),
            revision: RevisionId::parse("rev_1").unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            branch: "main".to_owned(),
            commit: None,
            root: None,
        },
        lease: Lease::new(3, 10),
        created_at: world.clock.now(),
    };
    block_on(world.jobs.enqueue(job)).unwrap();
    let entry = world.tick().expect("it acts");
    assert!(entry.done, "{entry:?}");
    assert!(entry.why.starts_with("apps waiting for a server need 512 MB"), "{}", entry.why);
}

#[test]
fn leaves_an_account_alone_when_its_scaling_is_off() {
    let world = World::new(1024, "2", ScalingMode::Off);
    world.place("prj_1", 1000);
    assert_eq!(world.tick(), None);
    assert_eq!(world.machines(), 0);
}
