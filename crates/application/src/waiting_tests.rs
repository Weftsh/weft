use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::{
    AgentReport, Arch, BuildEnd, EnvTarget, JobId, Lease, Placement, Project, ProjectId, ProjectSlug,
    RepoRef, RunCommand, ServerLabel,
};
use weft_testkit::block_on;

use super::*;
use crate::builds::BuildPolicy;
use crate::free_gate::Unbilled;
use crate::placing::ids_of;

#[path = "waiting_memory_tests.rs"]
mod memory;
#[path = "nothing_here_tests.rs"]
mod nothing;

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 99 };
const EVERY: &str = "prod,preview,build";
const X86: Option<Arch> = Some(Arch::X86_64);
const ARM: Option<Arch> = Some(Arch::Aarch64);

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn project(name: &str) -> Project {
    Project {
        id: ProjectId::parse(&format!("prj_{name}")).unwrap(),
        team: TeamId::first(),
        name: ProjectSlug::parse(name).unwrap(),
        repo: RepoRef::parse("acme/shop").unwrap(),
        root: None,
        access: weft_domain::AccessPolicy::default(),
        freeze: weft_domain::FreezePolicy::default(),
        memory: weft_domain::MemoryFigures::default(),
        firewall: weft_domain::Firewall::default(),
        production_branch: "main".to_owned(),
        branch_previews_enabled: true,
        auto_deploy: true,
        deploy_paths: Default::default(),
        worker_only: false,
        uptime_alerts_enabled: true,
        uptime_recovery_alerts: true,
        downtime_alert_delay_seconds: None,
        pause_alerts_during_deploy: None,
        imported_from: None,
        stopped: None,
        stops: 0,
        build: Default::default(),
        created_at: Timestamp::from_millis(0),
    }
}

/// A team whose `srv_1` runs `shop`, `blog` and `docs`, and whose `new` runs nowhere yet.
#[derive(Default)]
struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
    bucket: bool,
}

impl World {
    fn new() -> Self {
        let world = Self::default();
        world.says("srv_1", EVERY, X86);
        for name in ["shop", "blog", "docs"] {
            let app = Placement {
                project: project(name).id,
                environment: EnvTarget::Production,
                server: server("srv_1"),
                memory_mb: 512,
                placed_at: world.clock.now(),
            };
            block_on(world.servers.place(app)).unwrap();
        }
        world
    }

    fn says(&self, id: &str, labels: &str, arch: Option<Arch>) {
        let report = AgentReport { arch, builds_ahead: true, ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(self.servers.seen(&server(id), &TeamId::first(), &report, self.clock.now())).unwrap();
        let labels = ServerLabel::parse_set(labels).unwrap();
        block_on(self.servers.label(&TeamId::first(), &server(id), labels)).unwrap();
    }

    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Unbilled> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &self.ids,
            clock: &self.clock,
            policy: POLICY,
            gate: Unbilled,
        }
    }

    fn deploy(&self, name: &str) -> Revision {
        self.clock.advance(Duration::from_millis(1));
        block_on(self.builds().deploy(&project(name), "main", None)).unwrap().0
    }

    fn ours() -> [Project; 4] {
        ["shop", "blog", "docs", "new"].map(project)
    }

    fn asks(&self, id: &str) -> Option<Job> {
        let claim = self.builds();
        block_on(claim.claim_for(&server(id), &TeamId::first(), self.bucket, &Self::ours(), true))
            .unwrap()
            .job
    }

    /// `id` goes to work on a deploy of `name`.
    fn builds_a(&self, id: &str, name: &str) -> Job {
        self.deploy(name);
        let job = self.asks(id).unwrap();
        assert_eq!(job.kind.app().0, &project(name).id);
        job
    }

    fn reports(&self, job: &Job, id: &str, end: BuildEnd) {
        block_on(self.builds().report(&job.id, &server(id), end, Vec::new(), None, None)).unwrap();
    }

    /// Queues a one-off command for `blog` on `srv_1`, and has `srv_1` take it.
    fn runs_a_command(&self) {
        let id = JobId::parse("job_run").unwrap();
        let kind = weft_domain::JobKind::Run {
            run: id.clone(),
            project: project("blog").id,
            revision: RevisionId::parse("rev_live").unwrap(),
            environment: EnvTarget::Production,
            command: RunCommand::parse("true").unwrap(),
            server: server("srv_1"),
        };
        let job = Job { id, kind, lease: Lease::new(1, 9), created_at: self.clock.now() };
        block_on(self.jobs.enqueue(job)).unwrap();
        assert!(self.asks("srv_1").unwrap().kind.is_run());
    }

    /// The team's jobs, no app of which is on the move.
    async fn queue(&self) -> Queue {
        let (ours, now) = (ids_of(&Self::ours()), self.clock.now());
        let waiting = self.jobs.waiting(&ours, now).await.unwrap();
        let leased = self.jobs.leased(&ours, now).await.unwrap();
        let deploys = waiting.iter().filter(|job| job.kind.is_deploy());
        let named: BTreeSet<RevisionId> = deploys.map(|job| job.kind.revision().clone()).collect();
        let revisions: Vec<RevisionId> = named.iter().cloned().collect();
        Queue {
            prebuilds: self.jobs.prebuilds(&ours, &revisions, now).await.unwrap(),
            building: self.deployments.building(&ours, &named).await.unwrap(),
            unrouted: BTreeSet::new(),
            waiting,
            leased,
            now,
        }
    }

    fn behind(&self, deploy: &Revision) -> Option<Behind> {
        let builds = self.builds();
        let to = block_on(builds.where_to(&TeamId::first(), &Self::ours())).unwrap();
        assert_eq!(to.nowhere_for(deploy), None);
        to.behind(&block_on(self.queue()), &[deploy]).remove(&deploy.id)
    }

    /// The words `deploy` waits with, each project by its id's name; none while it waits for nobody.
    fn said(&self, deploy: &Revision) -> Option<String> {
        let name = |id: &ProjectId| Some(id.as_str().trim_start_matches("prj_").to_owned());
        self.behind(deploy).map(|behind| behind.said(self.bucket, name))
    }
}

const NEXT: &str = "srv_1 is building blog, and this build is next in line";

#[test]
fn a_deploy_waits_behind_the_build_its_server_is_at_work_on_and_the_older_ones() {
    let world = World::new();
    world.builds_a("srv_1", "blog");
    let docs = world.deploy("docs");
    let shop = world.deploy("shop");
    let last = world.deploy("shop");
    assert_eq!(world.said(&docs).as_deref(), Some(NEXT));
    let more = "srv_1 is building blog, and 1 more build comes before this one";
    assert_eq!(world.said(&shop).as_deref(), Some(more));
    let more = "srv_1 is building blog, and 2 more builds come before this one";
    assert_eq!(world.said(&last).as_deref(), Some(more));
}

#[test]
fn a_deploy_waits_behind_a_command_and_a_command_that_waits_is_no_build_before_it() {
    let world = World::new();
    world.runs_a_command();
    let shop = world.deploy("shop");
    let words = "srv_1 is running a command for blog, and this build is next in line";
    assert_eq!(world.said(&shop).as_deref(), Some(words));
}

#[test]
fn a_deploy_waits_for_nobody_once_its_build_began_or_while_its_server_is_idle() {
    let world = World::new();
    let shop = world.deploy("shop");
    assert_eq!(world.said(&shop), None, "srv_1 is at work on nothing");
    let job = world.asks("srv_1").unwrap();
    assert_eq!(world.said(&shop), None, "srv_1 builds it");
    let blog = world.deploy("blog");
    assert_eq!(world.said(&blog).as_deref(), Some("srv_1 is building shop, and this build is next in line"));
    world.reports(&job, "srv_1", BuildEnd::Ready);
    assert_eq!(world.said(&blog), None, "srv_1 is done");
}

#[test]
fn a_deploy_built_ahead_waits_for_nobody_until_its_builder_goes_quiet() {
    let world = World { bucket: true, ..World::new() };
    world.says("srv_2", EVERY, X86);
    let blog = world.builds_a("srv_1", "blog");
    let shop = world.deploy("shop");
    assert_eq!(world.said(&shop).as_deref(), Some(NEXT), "a bucket is there: nothing would help");
    let ahead = world.asks("srv_2").unwrap();
    assert!(ahead.kind.is_ahead());
    assert_eq!(world.said(&shop), None, "srv_2 builds it");
    world.clock.advance(Duration::from_secs(20));
    block_on(world.builds().renew(&blog.id, &server("srv_1"))).unwrap();
    world.clock.advance(Duration::from_secs(11));
    assert_eq!(world.said(&shop).as_deref(), Some(NEXT), "srv_2's lease ran out");
    let ahead = world.asks("srv_2").unwrap();
    world.reports(&ahead, "srv_2", BuildEnd::Ready);
    assert_eq!(world.said(&shop), None, "it is built, and srv_1 has yet to take it");
}

/// Another server builds an older deploy of `shop` ahead, and `srv_1` has nothing to do: the newer one waits all the same.
#[test]
fn a_deploy_waits_behind_an_older_one_of_its_app_wherever_that_is_built() {
    let world = World { bucket: true, ..World::new() };
    world.says("srv_2", EVERY, X86);
    let blog = world.builds_a("srv_1", "blog");
    world.deploy("shop");
    let newer = world.deploy("shop");
    let newest = world.deploy("shop");
    assert!(world.asks("srv_2").unwrap().kind.is_ahead());
    let one = "srv_1 is building blog, and 1 more build comes before this one";
    assert_eq!(world.said(&newer).as_deref(), Some(one), "its own server is at work");
    world.reports(&blog, "srv_1", BuildEnd::Ready);
    let earlier = "srv_2 is building an earlier deploy of shop, and";
    assert_eq!(world.said(&newer), Some(format!("{earlier} this build is next in line")));
    assert_eq!(world.said(&newest), Some(format!("{earlier} 1 more build comes before this one")));
}

#[test]
fn a_bucket_would_not_help_a_deploy_whose_app_has_an_older_one() {
    let world = World::new();
    world.says("srv_2", EVERY, X86);
    world.builds_a("srv_1", "shop");
    let shop = world.deploy("shop");
    let behind = world.behind(&shop).unwrap();
    assert_eq!(behind.works_on, WorksOn::EarlierDeploy(project("shop").id));
    assert_eq!(behind.could_build, None);
    let docs = world.deploy("docs");
    assert_eq!(world.behind(&docs).unwrap().could_build, Some(server("srv_2")));
    let docs = world.deploy("docs");
    assert_eq!(world.behind(&docs).unwrap().could_build, None, "an older deploy of docs comes first");
}

#[test]
fn a_bucket_would_help_where_an_idle_server_may_build_for_the_busy_one() {
    let could_build = |servers: &[(&str, &str, Option<Arch>)]| {
        let world = World::new();
        for (id, labels, arch) in servers {
            world.says(id, labels, *arch);
        }
        world.builds_a("srv_1", "blog");
        world.behind(&world.deploy("shop")).unwrap().could_build
    };
    assert_eq!(could_build(&[]), None, "the team has one server");
    assert_eq!(could_build(&[("srv_2", EVERY, X86)]), Some(server("srv_2")));
    assert_eq!(could_build(&[("srv_3", EVERY, X86), ("srv_2", EVERY, X86)]), Some(server("srv_2")));
    assert_eq!(could_build(&[("srv_2", "prod", X86)]), None, "srv_2 builds for nobody");
    assert_eq!(could_build(&[("srv_2", EVERY, ARM)]), None, "srv_2 has another kind of processor");
    assert_eq!(could_build(&[("srv_2", EVERY, None)]), None, "srv_1 carries `build`, and srv_2 said no kind");
    assert_eq!(
        could_build(&[("srv_1", "prod", X86), ("srv_2", EVERY, None)]),
        Some(server("srv_2")),
        "srv_1 carries no `build`"
    );
}

#[test]
fn a_server_at_work_could_not_build_it_now() {
    let world = World::new();
    world.builds_a("srv_1", "blog");
    world.says("srv_2", EVERY, X86);
    world.builds_a("srv_2", "new");
    let shop = world.deploy("shop");
    assert_eq!(world.behind(&shop).unwrap().could_build, None);
    world.says("srv_3", EVERY, X86);
    assert_eq!(world.behind(&shop).unwrap().could_build, Some(server("srv_3")));
}

#[test]
fn a_new_app_waits_behind_the_server_a_dry_run_names_and_no_bucket_would_help_it() {
    let world = World::new();
    world.builds_a("srv_1", "blog");
    let new = world.deploy("new");
    assert_eq!(world.said(&new).as_deref(), Some(NEXT));
    let shop = world.deploy("shop");
    let words = "srv_1 is building blog, and 1 more build comes before this one";
    assert_eq!(world.said(&shop).as_deref(), Some(words), "placement puts the new app on srv_1");
    world.says("srv_2", "build", X86);
    assert_eq!(
        world.behind(&new).unwrap().could_build,
        None,
        "nobody builds ahead for an app with no server"
    );
    world.says("srv_2", EVERY, X86);
    assert_eq!(world.said(&new), None, "srv_2 has nothing to do, and takes it");
}

/// `shop`'s deploy fails as it is built ahead: `srv_1` is yet to close its job, and builds nothing for it.
#[test]
fn a_deploy_that_failed_elsewhere_is_no_build_before_another() {
    let world = World { bucket: true, ..World::new() };
    world.says("srv_2", EVERY, X86);
    world.builds_a("srv_1", "blog");
    world.deploy("shop");
    let docs = world.deploy("docs");
    let ahead = world.asks("srv_2").unwrap();
    assert_eq!(ahead.kind.app().0, &project("shop").id);
    world.reports(&ahead, "srv_2", BuildEnd::Failed("npm run build exited with 1".to_owned()));
    assert_eq!(world.said(&docs).as_deref(), Some(NEXT));
}
