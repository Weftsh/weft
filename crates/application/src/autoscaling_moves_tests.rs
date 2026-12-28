//! The autoscaler and apps moving off the servers it made (decision 0071).

use weft_domain::{Arch, CustomDomain, Move, MoveCause, MoveEvent, MoveId, MovePhase};
use weft_ports::{DomainStore, MoveStore};
use weft_testkit::deployment_store::revision;

use super::*;
use crate::autoscale_moves::Did;

impl World {
    /// How many apps the autoscaler counts on `server`.
    fn apps_on(&self, server: &ServerId) -> u32 {
        let account = block_on(self.clouds.accounts(&self.team)).unwrap().remove(0);
        let made = block_on(self.clouds.servers(&self.team)).unwrap();
        let records = block_on(self.servers.list(&self.team)).unwrap();
        let whereabouts = block_on(self.autoscaling().moving().whereabouts()).unwrap();
        let pool = pool_of(
            account.max_servers,
            &made,
            &records,
            &whereabouts,
            None,
            Waiting::default(),
            self.clock.now(),
        );
        pool.servers.iter().find(|s| &s.id == server).unwrap().apps
    }

    /// A server Weft made, calling in with 4096 MB, running prj_1's production.
    fn made_running_an_app(&self) -> CloudServer {
        let made = self.made_and_called_in(4096);
        let placement = Placement {
            project: ProjectId::parse("prj_1").unwrap(),
            environment: EnvTarget::Production,
            server: made.id.clone(),
            memory_mb: 512,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
        made
    }

    /// Makes prj_1 the team's project, with a custom domain that reaches it by an address alone. Gives both.
    fn pinned(&self) -> (ProjectId, CustomDomain) {
        let project = weft_testkit::project_store::project("prj_1", self.team.as_str(), "shop");
        let (id, apex) = (project.id.clone(), CustomDomain::parse("shop.example", &[]).unwrap());
        block_on(self.projects.create(project)).unwrap();
        block_on(self.domains.add(&id, &apex)).unwrap();
        (id, apex)
    }
}

#[test]
fn drains_a_server_it_made_that_runs_apps_by_moving_them_to_the_others() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    let entry = world.tick().expect("it acts");
    assert!(entry.done, "{entry:?}");
    assert_eq!(
        entry.what,
        format!(
            "draining {} to remove it: its apps move to the team's other servers, one at a time",
            made.id
        )
    );
    assert_eq!(world.standing(&made.id), Standing::Draining);
    let moving = block_on(world.servers.moving()).unwrap();
    let booked: Vec<_> = moving.iter().map(|m| (m.from.as_str(), m.to.as_str(), m.phase, m.cause)).collect();
    assert_eq!(booked, [(made.id.as_str(), "srv_own", MovePhase::Booked, MoveCause::Autoscaler)]);
    let log = block_on(world.activity.recent(&world.team, 5)).unwrap();
    let said = format!("moving prj_1's production from {} to srv_own", made.id);
    assert!(log.iter().any(|e| e.by == AUTOSCALER && e.what == said), "{log:?}");
    assert_eq!((world.tick(), world.machines()), (None, 1), "kept while its app moves off it");
}

#[test]
fn keeps_a_server_whose_production_a_custom_domain_on_its_address_pins() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    world.pinned();
    assert_eq!(world.tick(), None, "nothing it may move off");
    assert_eq!(world.standing(&made.id), Standing::Active);
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

/// The only other server has another kind of processor, where the app's build may not run (decision 0094).
#[test]
fn keeps_a_server_whose_app_has_room_only_on_another_kind_of_processor_and_says_why_once() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    for (server, arch) in [(&id("srv_own"), Arch::Aarch64), (&made.id, Arch::X86_64)] {
        let report = AgentReport { arch: Some(arch), ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(world.servers.seen(server, &world.team, &report, world.clock.now())).unwrap();
    }
    let entry = world.tick().expect("it says");
    let made = made.id;
    assert_eq!(
        (entry.what, entry.done),
        (
            format!(
                "kept {made}: prj_1's production fits on no other server (srv_own has room, but another kind of \
                 processor than {made}): {made} keeps it"
            ),
            false
        )
    );
    assert_eq!((world.standing(&made), world.tick()), (Standing::Active, None), "said once");
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

/// The only other server has room, but its agent would hold the app to less than it has (decision 0257).
#[test]
fn keeps_a_server_whose_app_would_get_less_memory_on_the_only_other_and_says_why() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_called_in(4096).id;
    let (project, placed_at) = (ProjectId::parse("prj_1").unwrap(), world.clock.now());
    let environment = EnvTarget::Production;
    let app = Placement { project, environment, server: made.clone(), memory_mb: 2048, placed_at };
    block_on(world.servers.place(app)).unwrap();
    let entry = world.tick().expect("it says");
    let kept = format!(
        "kept {made}: prj_1's production fits on no other server (srv_own has room, but only for 512 MB"
    );
    assert!(entry.what.starts_with(&kept), "{entry:?}");
    assert_eq!((entry.done, world.standing(&made)), (false, Standing::Active));
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

/// prj_1 was deployed from a folder, and the team has no bucket: no other server can get its build. What was decided
/// before that is refused as it is applied, and says why; a look decides nothing of the kind, and says nothing.
#[test]
fn refuses_to_move_an_app_with_its_only_build_there_that_came_from_a_folder_since_it_was_decided() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app().id;
    let shop = weft_testkit::project_store::project("prj_1", world.team.as_str(), "shop");
    block_on(world.projects.create(shop)).unwrap();
    let folder = weft_domain::Revision {
        commit: None,
        ..revision("rev_1", "prj_1", weft_domain::RevisionStatus::Ready, 1)
    };
    block_on(world.deployments.add_revision(folder)).unwrap();
    let (to, project) = (id("srv_own"), ProjectId::parse("prj_1").unwrap());
    let relieved =
        block_on(world.autoscaling().relieve(&made, &to, &project, EnvTarget::Production, "")).unwrap();
    assert_eq!(relieved, None);
    assert!(
        block_on(world.activity.recent(&world.team, 5)).unwrap().iter().all(|e| !e.what.contains("shop"))
    );
    assert_eq!(
        block_on(world.autoscaling().drain_with_apps(&made, "")).unwrap(),
        Some(Did::ToTell(
            format!(
                "kept {made}: no other server can get the build of shop's production, which was deployed from a \
                 folder (connect a bucket with `weft storage connect` and deploy it again, or deploy it from its \
                 repository): {made} keeps its apps"
            ),
            false
        ))
    );
    assert_eq!(
        (world.standing(&made), world.tick(), world.tick()),
        (Standing::Active, None, None),
        "no look chooses it"
    );
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
    for kept in [InBucket::Unknown, InBucket::NotYet] {
        let waits = Autoscaling { bucket: Some(true), kept: &kept, ..world.autoscaling() };
        assert_eq!(block_on(waits.drain_with_apps(&made, "")).unwrap(), None, "{kept:?}");
        let relieved = block_on(waits.relieve(&made, &to, &project, EnvTarget::Production, "")).unwrap();
        assert_eq!((relieved, world.standing(&made)), (None, Standing::Active), "{kept:?}");
    }
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
    let with_a_bucket = Autoscaling { bucket: Some(true), kept: &InBucket::Held, ..world.autoscaling() };
    let drained = block_on(with_a_bucket.drain_with_apps(&made, "")).unwrap();
    assert!(matches!(drained, Some(Did::Told(_))), "the bucket has its build");
}

/// An app leaves the server for more memory (decision 0257): each look finds the same and says nothing, and the first once
/// the app runs on srv_own acts.
#[test]
fn says_nothing_of_a_server_an_app_leaves_for_memory_and_looks_again() {
    let world = World::new(8192, "2", ScalingMode::On);
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(8192)) };
    block_on(world.servers.seen(&id("srv_own"), &world.team, &report, world.clock.now())).unwrap();
    let made = world.made_running_an_app().id;
    let step = world.booked_off(&made, MoveCause::Memory, 1024);
    let kept = |after: &str| {
        assert_eq!(world.tick(), None, "{after}");
        let log = block_on(world.activity.recent(&world.team, 5)).unwrap();
        assert!(
            log.iter().all(|e| !e.what.contains(made.as_str()) || e.what.starts_with("added")),
            "{log:?}"
        );
        assert_eq!(world.standing(&made), Standing::Active, "{after}");
    };
    kept("booked");
    for event in [MoveEvent::Stage, MoveEvent::Switch] {
        assert!(step(event));
        kept(event.as_str());
    }
    assert!(step(MoveEvent::Start));
    world.tick();
    assert_eq!(world.standing(&made), Standing::Draining);
}

/// A drain whose first move has to wait, here for one that leaves already, is told of all the same.
#[test]
fn tells_of_a_drain_whose_first_move_has_to_wait() {
    let world = World::new(8192, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    let previews = Placement {
        project: ProjectId::parse("prj_2").unwrap(),
        environment: EnvTarget::Preview,
        server: made.id.clone(),
        memory_mb: 256,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(previews)).unwrap();
    let _leaving = world.booked_off(&made.id, MoveCause::Autoscaler, 512);
    let entry = world.tick().expect("it acts");
    let (what, made) = ("its apps move to the team's other servers, one at a time", made.id);
    assert_eq!((entry.what, entry.done), (format!("draining {made} to remove it: {what}"), true));
    assert!(entry.why.ends_with("below 30%"), "{}", entry.why);
    assert_eq!(world.standing(&made), Standing::Draining);
    assert_eq!(block_on(world.servers.moving()).unwrap().len(), 1, "nothing more is booked yet");
}

/// `StepToldMC.must-fail-split.cfg`: `server` stands as it did while the log cannot say that the autoscaler drains or keeps
/// it, and the next look does it and says `what`, once.
fn stands_so_only_once_told(world: &World, server: &ServerId, to: Standing, what: &str) {
    let from = world.standing(server);
    world.activity.refuse_for(&world.team);
    let looked = world.look(|_| Some(&world.cloud));
    assert!(looked.wrote.is_empty() && looked.failed.len() == 1, "{looked:?}");
    assert_eq!(world.standing(server), from);
    world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    assert_eq!(world.tick().expect("the next look does it").what, what);
    assert_eq!(world.standing(server), to);
    let log = block_on(world.activity.recent(&world.team, 20)).unwrap();
    assert_eq!(log.iter().filter(|e| e.what == what).count(), 1, "{log:?}");
}

#[test]
fn drains_an_empty_server_only_where_the_log_can_say_so() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_and_called_in(4096).id;
    let what = format!("draining {made}, which runs no apps, to remove it");
    stands_so_only_once_told(&world, &made, Standing::Draining, &what);
}

#[test]
fn keeps_a_server_it_was_removing_only_where_the_log_can_say_so() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app().id;
    let _leaving = world.drained_by(&made, MoveCause::Autoscaler);
    world.place("prj_9", 4000);
    let what = format!("kept {made}, which was being removed");
    stands_so_only_once_told(&world, &made, Standing::Active, &what);
}

/// `StepToldMC.must-fail-split.cfg`: no app moves while the log cannot say so, and the next look moves it and says `what`
/// because of `why`, once.
pub(super) fn moves_only_once_told(world: &World, what: &str, why: &str) {
    world.activity.refuse_for(&world.team);
    let looked = world.look(|_| Some(&world.cloud));
    assert!(looked.wrote.is_empty() && looked.failed.len() == 1, "{looked:?}");
    assert_eq!(world.under_way(), None);
    world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    let told = world.tick().expect("the next look moves it");
    assert_eq!((told.what.as_str(), told.why.as_str()), (what, why));
    assert_eq!((told.by.as_str(), told.done), (AUTOSCALER, true), "what it rests after");
    assert!(world.under_way().is_some());
    assert_eq!(world.tick(), None, "it rests");
    assert_eq!(block_on(world.activity.recent(&world.team, 20)).unwrap(), [told], "one entry");
}

#[test]
fn moves_an_app_off_a_busy_server_only_where_the_log_can_say_so() {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    for (server, name, percent) in [("srv_own", "shop", 60), ("srv_own", "blog", 30), ("srv_two", "docs", 10)]
    {
        world.calling(server, 4096);
        world.serving(name, server, Some("c0ffee"));
        world.used(&ProjectId::parse(&format!("prj_{name}")).unwrap(), server, percent);
    }
    moves_only_once_told(
        &world,
        "moving shop's production from srv_own to srv_two",
        "srv_own's apps used 90%, 90% and 90% of its 2 processors in the last 3 minutes, above 80%; srv_two is quiet \
         and has room for it",
    );
}

/// The server an app moved off forwards to it until the move is over: it is not destroyed before (decision 0071).
#[test]
fn destroys_no_server_an_app_has_moved_off_until_its_move_is_over() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    let step = world.drained_by(&made.id, MoveCause::Autoscaler);
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
        assert!(step(event));
        assert_eq!(world.apps_on(&made.id), 1, "{event:?}: it still forwards");
        assert_eq!(world.tick(), None, "{event:?}");
    }
    assert_eq!((world.machines(), world.standing(&made.id)), (1, Standing::Draining));
    assert!(step(MoveEvent::End));
    assert_eq!(world.apps_on(&made.id), 0);
    let destroyed = world.tick().expect("it acts");
    assert_eq!(destroyed.what, format!("destroyed {} in hetzner", made.id));
}

/// A person drained a server Weft made of a production whose domain reaches it by the server's address: the server
/// forwards for that domain once the move is over, so it stays until its owner points the domain elsewhere.
#[test]
fn keeps_a_server_that_still_forwards_a_custom_domain_on_its_address() {
    let world = World::new(4096, "2", ScalingMode::On);
    let made = world.made_running_an_app();
    let (project, apex) = world.pinned();
    let step = world.drained_by(&made.id, MoveCause::Drain);
    for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End] {
        assert!(step(event));
    }
    assert_eq!(world.apps_on(&made.id), 1, "it forwards shop.example");
    assert_eq!(world.tick(), None, "kept");
    assert_eq!((world.machines(), world.standing(&made.id)), (1, Standing::Draining));
    block_on(world.domains.remove(&project, &apex)).unwrap();
    assert_eq!(world.apps_on(&made.id), 0);
    let destroyed = world.tick().expect("it acts once nothing reaches it");
    assert_eq!(destroyed.what, format!("destroyed {} in hetzner", made.id));
}

impl World {
    /// `server`, draining, with prj_1's production booked to srv_own for `cause`: each step taken through `step`.
    fn drained_by<'w>(&'w self, server: &ServerId, cause: MoveCause) -> impl Fn(MoveEvent) -> bool + 'w {
        block_on(self.servers.stand(server, Standing::Active, Standing::Draining, true)).unwrap();
        self.booked_off(server, cause, 512)
    }

    /// prj_1's production booked off `server` to srv_own for `cause`, with `memory_mb` there.
    fn booked_off(
        &self,
        server: &ServerId,
        cause: MoveCause,
        memory_mb: u64,
    ) -> impl Fn(MoveEvent) -> bool + '_ {
        let moving = Move {
            id: MoveId::parse("mov_1").unwrap(),
            team: TeamId::first(),
            project: ProjectId::parse("prj_1").unwrap(),
            environment: EnvTarget::Production,
            from: server.clone(),
            to: id("srv_own"),
            memory_mb,
            phase: MovePhase::Booked,
            cause,
            booked_at: self.clock.now(),
            changed_at: self.clock.now(),
            names_at: None,
            led_at: None,
            why: None,
        };
        assert!(block_on(self.servers.book(moving)).unwrap());
        move |event| {
            block_on(self.servers.advance(&MoveId::parse("mov_1").unwrap(), event, self.clock.now(), None))
                .unwrap()
        }
    }
}
