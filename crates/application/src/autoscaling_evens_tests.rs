//! The autoscaler evening a full and an almost empty server out (decision 0246), one app at a time.

use weft_domain::{Move, MoveEvent, MoveId, RevisionStatus, ServerLabel};
use weft_ports::{DeploymentStore, MoveStore};
use weft_testkit::deployment_store::revision;

use super::*;
use crate::moving::MoveStep;

impl World {
    /// The team's server `server`, calling in with `memory_mb` and 2 processors.
    pub(super) fn calling(&self, server: &str, memory_mb: u64) {
        let report = AgentReport { cpus: Some(2), ..AgentReport::new("0.1.0", Some(memory_mb)) };
        block_on(self.servers.seen(&id(server), &self.team, &report, self.clock.now())).unwrap();
    }

    /// `name`'s production, 512 MB of `server`, serving a deployment of a commit, or of a folder.
    pub(super) fn serving(&self, name: &str, server: &str, commit: Option<&str>) {
        let prj = format!("prj_{name}");
        let project = weft_testkit::project_store::project(&prj, self.team.as_str(), name);
        let placement = Placement {
            project: project.id.clone(),
            environment: EnvTarget::Production,
            server: id(server),
            memory_mb: 512,
            placed_at: self.clock.now(),
        };
        block_on(self.projects.create(project)).unwrap();
        block_on(self.servers.place(placement)).unwrap();
        let ready = weft_domain::Revision {
            commit: commit.map(str::to_owned),
            ..revision(&format!("rev_{name}"), &prj, RevisionStatus::Ready, 1)
        };
        block_on(self.deployments.add_revision(ready)).unwrap();
    }

    /// `project`'s newest deployment is of a folder.
    pub(super) fn folder_deployed(&self, project: &str) {
        let folder = weft_domain::Revision {
            commit: None,
            ..revision(&format!("rev_folder_{project}"), project, RevisionStatus::Ready, 9)
        };
        block_on(self.deployments.add_revision(folder)).unwrap();
    }

    pub(super) fn full(&self, server: &str, names: &[&str]) {
        self.calling(server, u64::try_from(names.len()).unwrap() * 512);
        names.iter().for_each(|name| self.serving(name, server, Some("c0ffee")));
    }

    /// The one move under way.
    pub(super) fn under_way(&self) -> Option<Move> {
        let moving = block_on(self.servers.moving()).unwrap();
        assert!(moving.len() <= 1, "one at a time: {moving:?}");
        moving.into_iter().next()
    }

    fn step(&self, id: &MoveId, event: MoveEvent) {
        assert!(block_on(self.servers.advance(id, event, self.clock.now(), None)).unwrap(), "{event:?}");
    }

    /// Five minutes go by, and every server goes on calling in.
    pub(super) fn cooled_down(&self) {
        self.clock.advance(Duration::from_secs(300));
        for server in block_on(self.servers.list(&self.team)).unwrap() {
            self.calling(server.id.as_str(), server.memory_mb.unwrap());
        }
    }

    /// How many apps each server has, by its id.
    fn apps(&self) -> Vec<(String, usize)> {
        let placements = block_on(self.servers.placements()).unwrap();
        let servers = block_on(self.servers.list(&self.team)).unwrap();
        let on = |id: &ServerId| placements.iter().filter(|p| &p.server == id).count();
        servers.iter().map(|s| (s.id.to_string(), on(&s.id))).collect()
    }
}

/// srv_a and srv_own full with two apps each, of 1024 MB, and srv_z empty.
fn uneven(mode: ScalingMode) -> World {
    let world = World::new(1024, "2", mode);
    world.full("srv_a", &["a1", "a2"]);
    world.full("srv_own", &["o1", "o2"]);
    world.calling("srv_z", 4096);
    world
}

#[test]
fn moves_one_app_after_the_other_until_no_two_servers_are_far_apart_and_then_nothing() {
    let world = uneven(ScalingMode::On);
    let mut said = Vec::new();
    while let Some(entry) = world.tick() {
        said.push((entry.what, entry.why, entry.done));
        assert!(said.len() < 10, "it goes on for ever: {said:?}");
        let booked = world.under_way().expect("it moves an app");
        assert_eq!(world.tick(), None, "it cools down");
        for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
            world.cooled_down();
            assert_eq!(world.tick(), None, "one at a time, before {event:?}");
            world.step(&booked.id, event);
        }
        world.step(&booked.id, MoveEvent::End);
        world.cooled_down();
    }
    let what = |app: &str, from: &str| format!("moving {app}'s production from {from} to srv_z");
    let why = |from: &str, share: u32| {
        format!("{from} has 100% of its memory set aside and srv_z {share}%: moving an app evens them out")
    };
    assert_eq!(
        said,
        [(what("a1", "srv_a"), why("srv_a", 0), true), (what("o1", "srv_own"), why("srv_own", 12), true),]
    );
    let apps = [("srv_a", 1), ("srv_own", 1), ("srv_z", 2)].map(|(id, n)| (id.to_owned(), n));
    assert_eq!(world.apps(), apps);
}

#[test]
fn evens_servers_out_only_where_the_log_can_say_so() {
    super::moves::moves_only_once_told(
        &uneven(ScalingMode::On),
        "moving a1's production from srv_a to srv_z",
        "srv_a has 100% of its memory set aside and srv_z 0%: moving an app evens them out",
    );
}

impl World {
    /// Books the move the next look decides on: its app.
    fn moves_next(&self) -> Option<String> {
        self.tick()?;
        self.under_way().map(|m| m.project.to_string())
    }

    /// The move under way is cancelled: its target says that it cannot build the app.
    pub(super) fn cancel_it(&self) {
        let booked = self.under_way().expect("a move is under way");
        let failed = MoveStep::Failed("no space left".to_owned());
        let cancelled = block_on(self.autoscaling().moving().report(&booked.to, &booked.id, failed));
        assert!(cancelled.unwrap());
    }
}

#[test]
fn takes_another_app_once_a_move_is_cancelled_and_the_same_one_again_a_day_later() {
    let world = uneven(ScalingMode::On);
    let next = || {
        let app = world.moves_next();
        world.cancel_it();
        world.cooled_down();
        app.unwrap()
    };
    assert_eq!([next(), next(), next(), next()], ["prj_a1", "prj_a2", "prj_o1", "prj_o2"]);
    assert_eq!(world.tick(), None, "each of them rests");
    world.clock.advance(Duration::from_secs(24 * 60 * 60 - 1501));
    world.cooled_down();
    assert_eq!(world.tick(), None, "a second short of a day");
    world.clock.advance(Duration::from_secs(1));
    world.calling("srv_a", 1024);
    assert_eq!(next(), "prj_a1");
}

/// The team has no bucket, so no other server can get its build (decision 0071).
#[test]
fn leaves_an_app_that_came_from_a_folder_and_takes_another() {
    let world = World::new(1024, "2", ScalingMode::On);
    world.calling("srv_own", 1024);
    world.serving("a1", "srv_own", None);
    world.serving("a2", "srv_own", Some("c0ffee"));
    world.calling("srv_z", 4096);
    assert_eq!(world.moves_next().as_deref(), Some("prj_a2"));
}

/// One of its deployments did, a branch's: its previews move together or not at all.
#[test]
fn leaves_the_previews_of_a_project_one_of_which_came_from_a_folder() {
    let world = World::new(1024, "2", ScalingMode::On);
    world.calling("srv_own", 1024);
    world.serving("a1", "srv_own", Some("c0ffee"));
    let previews = Placement {
        project: ProjectId::parse("prj_a1").unwrap(),
        environment: EnvTarget::Preview,
        server: id("srv_own"),
        memory_mb: 512,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(previews)).unwrap();
    for (name, commit) in [("one", Some("c0ffee")), ("two", None)] {
        let preview = weft_domain::Revision {
            branch: name.to_owned(),
            environment: EnvTarget::Preview,
            commit: commit.map(str::to_owned),
            ..revision(&format!("rev_{name}"), "prj_a1", RevisionStatus::Ready, 2)
        };
        block_on(world.deployments.add_revision(preview)).unwrap();
    }
    world.calling("srv_z", 4096);
    world.tick();
    let moved = world.under_way().expect("production moves");
    assert_eq!(moved.environment, EnvTarget::Production);
    world.cancel_it();
    world.cooled_down();
    assert_eq!(world.tick(), None, "nothing else may");
}

/// At the limit, a project's previews waiting for room: srv_own and the server Weft made are full, and srv_z takes
/// productions alone.
fn at_the_limit(mode: ScalingMode) -> (World, ServerId) {
    let world = World::new(1024, "1", mode);
    world.confirm_an_address();
    let made = world.made_and_called_in(1024).id;
    world.full(made.as_str(), &["m1", "m2"]);
    world.full("srv_own", &["o1", "o2"]);
    world.calling("srv_z", 1280);
    let productions = ServerLabel::parse_set("prod").unwrap();
    assert!(block_on(world.servers.label(&world.team, &id("srv_z"), productions)).unwrap());
    world.waiting_build_of(&world.team, "prj_waits", EnvTarget::Preview);
    (world, made)
}

/// The hold is said once no app is left to move, once, and not while one is: neither in the cooldown, nor while the move
/// that may make the room is on its way.
#[test]
fn says_that_it_holds_at_the_limit_only_once_no_app_is_left_to_move() {
    let (world, _) = at_the_limit(ScalingMode::On);
    for _ in 0..4 {
        let entry = world.tick().expect("it moves an app");
        assert!(entry.done && entry.what.starts_with("moving "), "{entry:?}");
        assert_eq!(world.tick(), None, "in the cooldown");
        world.cooled_down();
        assert_eq!(world.tick(), None, "while it is on its way");
        assert_eq!(world.alerts(), Vec::<String>::new());
        world.cancel_it();
        if world.apps_left() {
            assert_eq!(world.tick(), None, "in the cooldown, with an app left");
            world.cooled_down();
        }
    }
    let held = world.tick().expect("it says that it holds");
    assert!(!held.done && held.what.starts_with("held at the limit of 1 server in hetzner"), "{held:?}");
    assert_eq!((world.tick(), world.alerts()), (None, vec![held.what]), "said and mailed once");
}

/// A move's window ends ten minutes after its app runs on the target, so the mover's line that it "moved" comes after the
/// hold. It ends what was told before the hold, which is not told again.
#[test]
fn says_the_hold_once_though_the_move_before_it_ends_after_it() {
    let world = World::new(1024, "1", ScalingMode::On);
    world.confirm_an_address();
    let made = world.made_and_called_in(2048).id;
    world.full(made.as_str(), &["m1", "m2", "m3", "m4"]);
    world.full("srv_own", &["o1", "o2", "o3", "o4"]);
    world.calling("srv_z", 700);
    let mut said = Vec::new();
    for _ in 0..12 {
        said.extend(world.tick().map(|e| e.what));
        let moving = block_on(world.servers.moving()).unwrap();
        for booked in moving.iter().filter(|m| m.phase.holds_room()) {
            for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start] {
                world.step(&booked.id, event);
            }
            assert!(block_on(world.servers.lead(&booked.id, world.clock.now())).unwrap());
        }
        world.cooled_down();
        block_on(world.autoscaling().moving().step(false, &world.autoscaling().builds())).unwrap();
    }
    let log = block_on(world.activity.recent_by(&world.team, AUTOSCALER, 50)).unwrap();
    let log: Vec<&str> = log.iter().rev().map(|e| e.what.as_str()).collect();
    let held = log
        .iter()
        .position(|w| w.starts_with("held at the limit"))
        .unwrap_or_else(|| panic!("no hold: {log:#?}"));
    assert!(log[held..].iter().any(|w| w.starts_with("moved ")), "a move ends after the hold: {log:#?}");
    let holds = said.iter().filter(|w| w.starts_with("held at the limit")).count();
    assert_eq!((holds, world.alerts().len()), (1, 1), "said and mailed once: {log:#?}");
}

impl World {
    /// Whether any app has not been asked to move in this test.
    fn apps_left(&self) -> bool {
        let apps = block_on(self.servers.placements()).unwrap();
        apps.iter().any(|p| block_on(self.servers.last_move(&p.project, p.environment)).unwrap().is_none())
    }
}

#[test]
fn only_says_what_it_would_move_in_a_dry_run_and_does_nothing_when_off() {
    let (world, made) = at_the_limit(ScalingMode::DryRun);
    let entry = world.tick().expect("it says");
    assert!(!entry.done);
    let from = if made.as_str() < "srv_own" { made.to_string() } else { "srv_own".to_owned() };
    assert_eq!(entry.what, format!("would move an app off {from} to srv_z"));
    assert_eq!((world.tick(), world.under_way()), (None, None), "said once, and nothing moves");
    let (off, _) = at_the_limit(ScalingMode::Off);
    assert_eq!((off.tick(), off.under_way()), (None, None));
}

/// The team's servers are level, and another team's are not: neither its servers nor its moves count, and no app is asked
/// anything.
#[test]
fn weighs_no_other_teams_servers_and_reads_nothing_more_where_no_two_are_far_apart() {
    let world = World::new(1024, "2", ScalingMode::On);
    world.calling("srv_own", 1024);
    world.serving("a1", "srv_own", Some("c0ffee"));
    world.calling("srv_z", 1024);
    world.serving("a2", "srv_z", Some("c0ffee"));
    let theirs = TeamId::parse("team_b").unwrap();
    for server in ["srv_t1", "srv_t2"] {
        let report = AgentReport { cpus: Some(2), ..AgentReport::new("0.1.0", Some(1024)) };
        block_on(world.servers.seen(&id(server), &theirs, &report, world.clock.now())).unwrap();
    }
    for name in ["t1", "t2"] {
        world.serving(name, "srv_t1", Some("c0ffee"));
    }
    assert_eq!((world.tick(), world.under_way()), (None, None));
    assert_eq!(world.servers.apps_asked(), 0);

    // Another team's move on its way holds nothing of ours up.
    let theirs = Autoscaling { team: &theirs, ..world.autoscaling() };
    let t1 = ProjectId::parse("prj_t1").unwrap();
    let moved = block_on(theirs.moving().relieve(
        &id("srv_t1"),
        &id("srv_t2"),
        &t1,
        EnvTarget::Production,
        &theirs.builds(),
        "",
    ));
    assert!(moved.unwrap().is_some());
    world.serving("a3", "srv_z", Some("c0ffee"));
    world.calling("srv_new", 1024);
    assert_eq!(world.tick().map(|e| e.what), Some("moving a2's production from srv_z to srv_new".to_owned()));
    assert_eq!(world.servers.apps_asked(), 1, "the app the rule names, and no other");
}
