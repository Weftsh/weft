//! Which apps a turn books a move for memory for (decision 0257), and where to: the code against `BookForMemory`, `Cancel`
//! and `ComesToRest` in `specs/tla/AppMemory.tla`.

use std::time::Duration;

use weft_adapter_fakes::{MemoryAbuse, MemoryJobs};
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::{BuildEnd, CustomDomain, MemoryFigure, MemoryFigures, Removed, Revision};
use weft_ports::{AbuseStore, DomainStore, Settings};

use super::*;
use crate::builds::{BuildPolicy, Builds};
use crate::deployments::Deployments;
use crate::free_gate::Unbilled;
use crate::moving_for_memory::{DeploysWait, RoomMade};

const POLICY: BuildPolicy = BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 99 };
const MOVING: &str = "memory: moving shop's production from srv_1 to srv_2 (its next deploy needs 2048 MB, and srv_1 has \
                      room for 1200 MB)";

#[path = "memory_answers_tests.rs"]
mod said_and_done;
#[path = "moving_for_memory_still_short_tests.rs"]
mod still_short;

struct Waits {
    world: World,
    jobs: MemoryJobs,
    abuse: MemoryAbuse,
}

/// srv_1 has 1200 MB and runs `shop` with 512 of them, live from a commit, whose project says 2048. srv_2 has the most
/// room, srv_3 as much as shop needs.
fn short() -> Waits {
    let waits = Waits { world: World::new(), jobs: MemoryJobs::default(), abuse: MemoryAbuse::default() };
    waits.call_in();
    waits.runs_live("shop", Some("a"));
    waits.says("shop", "2048");
    waits
}

impl Waits {
    fn call_in(&self) {
        for (id, memory_mb) in [("srv_1", 1200), ("srv_2", 8192), ("srv_3", 2048)] {
            self.has(id, memory_mb);
        }
    }

    fn has(&self, id: &str, memory_mb: u64) {
        let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(memory_mb)) };
        block_on(self.world.servers.seen(&server(id), &self.world.team, &report, self.world.clock.now()))
            .unwrap();
    }

    fn project(&self, name: &str) -> Project {
        let projects = block_on(self.world.projects.list(&self.world.team)).unwrap();
        projects.into_iter().find(|p| p.id.as_str() == name).unwrap()
    }

    /// `name`'s production is on srv_1 and live, from the commit `from` or a folder.
    fn runs_live(&self, name: &str, from: Option<&str>) {
        self.world.runs(name, "srv_1");
        self.goes_live(name, from);
    }

    fn goes_live(&self, name: &str, from: Option<&str>) {
        let commit = from.map(|digit| digit.repeat(40));
        let Builds { deployments: store, ids, clock, .. } = self.builds();
        let of = Deployments { store, ids, clock };
        let made = block_on(of.start(&self.project(name), "main", commit)).unwrap();
        self.ends(&made, BuildEnd::Ready);
    }

    fn ends(&self, made: &Revision, end: BuildEnd) {
        let Builds { deployments: store, ids, clock, .. } = self.builds();
        let of = Deployments { store, ids, clock };
        block_on(of.finish(&made.project, &made.id, end, Vec::new(), None, None)).unwrap();
    }

    fn builds(
        &self,
    ) -> Builds<'_, MemoryJobs, MemoryDeployments, MemoryServers, SequentialIds, ManualClock, Unbilled> {
        Builds {
            jobs: &self.jobs,
            deployments: &self.world.deployments,
            servers: &self.world.servers,
            ids: &self.world.ids,
            clock: &self.world.clock,
            policy: POLICY,
            gate: Unbilled,
        }
    }

    fn says(&self, name: &str, figure: &str) {
        let figure = MemoryFigure::parse(figure).unwrap();
        let mut change = |settings: &mut Settings| {
            settings.memory = MemoryFigures { production: figure, previews: figure };
            true
        };
        block_on(self.world.projects.change_settings(&self.project(name).id, &mut change)).unwrap().unwrap();
    }

    /// A deploy of `name`'s `branch`, a second after whatever came before it.
    fn deploys(&self, name: &str, branch: &str) -> Revision {
        self.world.clock.advance(Duration::from_secs(1));
        block_on(self.builds().deploy(&self.project(name), branch, Some("b".repeat(40)))).unwrap().0
    }

    fn makes_room(&self, ids: &impl Ids) -> bool {
        self.room_made(ids).booked
    }

    fn room_made(&self, ids: &impl Ids) -> RoomMade {
        self.tries_to_make_room(ids).unwrap()
    }

    fn tries_to_make_room(&self, ids: &impl Ids) -> Result<RoomMade, MoveError> {
        let world = &self.world;
        let asked: Vec<_> =
            block_on(world.projects.list(&world.team)).unwrap().into_iter().map(|p| p.id).collect();
        let builds = world.builds();
        let deploys = DeploysWait { jobs: &self.jobs, builds: &builds, abuse: &self.abuse };
        let Moving { team, servers, projects, activity, domains, published, clock, .. } = world.moving();
        let moving = Moving { team, servers, projects, activity, domains, published, ids, clock };
        block_on(moving.make_room(&asked, deploys))
    }

    /// One turn of the loop, half a minute after the last, with every server calling in: whether it booked a move for memory.
    fn turn(&self) -> bool {
        self.world.clock.advance(Duration::from_secs(30));
        self.call_in();
        self.world.step();
        self.makes_room(&self.world.ids)
    }

    /// Every move there ever was off srv_1, the first first: its app, where to, and how far it is.
    fn moves(&self) -> Vec<(String, String, MovePhase)> {
        let mut off = block_on(self.world.servers.moves_off(&server("srv_1"))).unwrap();
        off.reverse();
        off.into_iter().map(|m| (m.project.to_string(), m.to.to_string(), m.phase)).collect()
    }

    fn under_way(&self) -> Move {
        let mut moving = block_on(self.world.servers.moving_in(&self.world.team)).unwrap();
        moving.retain(|m| m.phase.under_way());
        assert_eq!(moving.len(), 1, "{moving:?}");
        moving.remove(0)
    }

    fn cannot_stage(&self) {
        let moving = self.under_way();
        assert!(self.world.report(moving.to.as_str(), &moving.id, MoveStep::Failed("no disk".to_owned())));
    }

    /// Nothing is booked, now or at the next turn, and the log has nothing of it.
    fn stays(&self, why: &str) {
        for _ in 0..2 {
            assert!(!self.turn(), "{why}");
        }
        assert_eq!((self.moves(), self.world.log()), (vec![], vec![]), "{why}");
    }
}

fn a_move(app: &str, to: &str, phase: MovePhase) -> (String, String, MovePhase) {
    (app.to_owned(), to.to_owned(), phase)
}

#[test]
fn an_app_whose_deploy_finds_no_room_moves_with_its_whole_new_figure_and_the_log_says_why() {
    let waits = short();
    waits.stays("no deploy waits");
    waits.deploys("shop", "main");
    assert!(waits.turn());
    let booked = waits.under_way();
    assert_eq!((booked.to.as_str(), booked.memory_mb, booked.cause), ("srv_2", 2048, MoveCause::Memory));
    assert_eq!(waits.world.log(), [MOVING]);
    assert!(!waits.turn(), "it moves already");
    assert_eq!(waits.world.log(), [MOVING]);
}

#[test]
fn the_app_that_waited_longest_goes_first_and_the_next_once_its_server_leaves_no_other() {
    let waits = short();
    // By name `blog` comes first, and its first deploy is the oldest there is: its newest says how long it waits.
    waits.runs_live("blog", Some("a"));
    waits.says("blog", "2048");
    waits.deploys("blog", "main");
    waits.deploys("shop", "main");
    waits.deploys("blog", "main");
    assert!(waits.turn());
    assert!(!waits.turn(), "srv_1 leaves one app at a time");
    assert_eq!(waits.moves(), [a_move("shop", "srv_2", MovePhase::Booked)]);
    let shop = waits.under_way().id;
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        assert!(waits.world.report(from, &shop, step));
    }
    assert!(waits.turn());
    assert_eq!(waits.under_way().project.as_str(), "blog");
}

#[test]
fn while_another_app_moves_off_its_server_the_deploy_waits() {
    let waits = short();
    waits.runs_live("blog", Some("a"));
    let (blog, builds) = (waits.project("blog").id, waits.world.builds());
    let (from, to, moving) = (server("srv_1"), server("srv_3"), waits.world.moving());
    let relieved = block_on(moving.relieve(&from, &to, &blog, EnvTarget::Production, &builds, ""));
    assert!(relieved.unwrap().is_some());
    waits.deploys("shop", "main");
    assert!(!waits.turn());
    assert_eq!(waits.moves(), [a_move("blog", "srv_3", MovePhase::Booked)]);
}

#[test]
fn nothing_is_booked_once_the_figure_is_lowered_or_fits_where_the_app_runs() {
    let waits = short();
    waits.deploys("shop", "main");
    waits.says("shop", "1200");
    waits.stays("it says 1200 now, which srv_1 has");

    let waits = short();
    waits.deploys("shop", "main");
    waits.has("srv_1", 2048);
    assert!(!waits.makes_room(&waits.world.ids), "srv_1 has 2048 now");
    assert_eq!((waits.moves(), waits.world.log()), (vec![], vec![]));
}

#[test]
fn nothing_is_booked_for_a_deploy_that_has_ended_or_whose_preview_was_removed() {
    let waits = short();
    let deploy = waits.deploys("shop", "main");
    waits.ends(&deploy, BuildEnd::Failed("no".to_owned()));
    waits.stays("it ended, and its job waits on");

    let waits = short();
    let (project, now) = (waits.project("shop").id, waits.world.clock.now());
    let environment = EnvTarget::Preview;
    let previews = Placement {
        project: project.clone(),
        environment,
        server: server("srv_1"),
        memory_mb: 256,
        placed_at: now,
    };
    block_on(waits.world.servers.place(previews)).unwrap().unwrap();
    waits.deploys("shop", "feature");
    let removed = Removed { at: now, by: "octocat".to_owned() };
    block_on(waits.world.deployments.remove_branch(&project, "feature", None, removed)).unwrap();
    waits.stays("its preview is gone, and its job waits on");
}

#[test]
fn nothing_is_booked_for_an_app_that_has_no_server_yet() {
    let waits = short();
    waits.deploys("shop", "feature");
    waits.stays("shop's previews run nowhere");
}

/// The rule's own reasons, each read for the app it is about.
#[test]
fn an_app_that_is_pinned_to_its_server_or_taken_down_stays() {
    let waits = short();
    waits.deploys("shop", "main");
    let (project, apex) = (waits.project("shop").id, CustomDomain::parse("shop.example", &[]).unwrap());
    block_on(waits.world.domains.add(&project, &apex)).unwrap();
    waits.stays("a domain reaches it by srv_1's address");

    let waits = short();
    waits.deploys("shop", "main");
    let (by, at) = (TakenDownBy::Operator, waits.world.clock.now());
    let down = Takedown { project, by, reason: "phishing".to_owned(), at };
    block_on(waits.abuse.take_down(&down)).unwrap();
    waits.stays("it is taken down");
}

#[test]
fn a_move_that_is_booked_goes_on_to_its_end_when_the_figure_is_lowered_meanwhile() {
    let waits = short();
    waits.deploys("shop", "main");
    assert!(waits.turn());
    waits.says("shop", "512");
    assert!(!waits.turn());
    let booked = waits.under_way();
    assert!(waits.world.report("srv_2", &booked.id, MoveStep::Staged));
    assert!(!waits.turn());
    assert!(waits.world.report("srv_1", &booked.id, MoveStep::Stopped));
    let placed = block_on(waits.world.servers.placements()).unwrap().remove(0);
    assert_eq!((placed.server.as_str(), placed.memory_mb), ("srv_2", 2048));
}

#[test]
fn an_app_from_a_folder_is_left_alone_while_the_bucket_cannot_be_read() {
    let mut waits = short();
    waits.runs_live("blog", None);
    waits.says("blog", "2048");
    waits.deploys("blog", "main");
    waits.world.bucket = InBucket::Unknown;
    waits.stays("whether another server can get its build cannot be told");
    waits.deploys("shop", "main");
    assert!(waits.turn(), "shop's is of a commit, which any server can build");
    assert_eq!(waits.moves(), [a_move("shop", "srv_2", MovePhase::Booked)]);
}

/// The team connected its bucket after the build was made: nothing is booked, so nothing is called off and srv_2 is not
/// passed by.
#[test]
fn an_app_from_a_folder_moves_once_the_bucket_holds_its_build_and_not_before() {
    let mut waits = short();
    waits.runs_live("blog", None);
    waits.says("blog", "2048");
    waits.deploys("blog", "main");
    waits.world.bucket = InBucket::NotYet;
    for _ in 0..3 {
        waits.stays("the bucket does not hold its build yet");
    }
    waits.world.bucket = InBucket::Held;
    assert!(waits.turn());
    assert_eq!(waits.moves(), [a_move("blog", "srv_2", MovePhase::Booked)]);
}

/// As each move gets its id, which is after all that is read and before the booking, srv_2 begins to drain.
struct DrainsMeanwhile<'a>(&'a World);

impl Ids for DrainsMeanwhile<'_> {
    fn next(&self, prefix: &str) -> String {
        let (is, to) = (Standing::Active, Standing::Draining);
        assert!(block_on(self.0.servers.stand(&server("srv_2"), is, to, false)).unwrap());
        self.0.ids.next(prefix)
    }
}

#[test]
fn a_booking_the_store_refuses_is_told_nobody_and_the_next_turn_looks_again() {
    let waits = short();
    waits.deploys("shop", "main");
    assert!(!waits.makes_room(&DrainsMeanwhile(&waits.world)));
    assert_eq!((waits.moves(), waits.world.log()), (vec![], vec![]));
    assert!(waits.turn());
    assert_eq!(waits.moves(), [a_move("shop", "srv_3", MovePhase::Booked)]);
}

#[test]
fn a_move_for_memory_is_booked_only_once_the_log_can_say_so() {
    let waits = short();
    waits.deploys("shop", "main");
    waits.world.activity.refuse_for(&waits.world.team);
    waits.tries_to_make_room(&waits.world.ids).unwrap_err();
    assert_eq!(waits.moves(), []);
    waits.world.activity.refuse_for(&TeamId::parse("team_other").unwrap());
    assert!(waits.turn());
    assert_eq!(waits.world.log(), [MOVING]);
}

#[test]
fn an_app_lands_on_the_next_server_with_room_where_the_first_cannot_stage_its_build() {
    let waits = short();
    waits.deploys("shop", "main");
    assert!(waits.turn());
    waits.cannot_stage();
    assert!(waits.turn());
    let booked = waits.under_way();
    for (from, step) in
        [("srv_3", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_3", MoveStep::Running)]
    {
        assert!(waits.world.report(from, &booked.id, step));
    }
    assert_eq!(waits.world.where_is("shop"), "srv_3");
}

/// `AppMemoryMC.must-fail-again.cfg`: the one server with room, which cancelled, would be booked again and again.
#[test]
fn a_server_that_cancelled_is_passed_by_until_the_app_is_deployed_again() {
    let waits = short();
    let fills = |id: &str| {
        let project = ProjectId::parse("docs").unwrap();
        let (server, placed_at) = (server(id), waits.world.clock.now());
        let docs =
            Placement { project, environment: EnvTarget::Production, server, memory_mb: 512, placed_at };
        block_on(waits.world.servers.place(docs)).unwrap().unwrap();
    };
    fills("srv_3");
    waits.deploys("shop", "main");
    assert!(waits.turn());
    // Made while the move is booked, which is cancelled after it: the newest deploy passes srv_2 by too.
    waits.deploys("shop", "main");
    waits.cannot_stage();
    for turn in 0..10 {
        assert!(!waits.turn(), "turn {turn}");
    }
    assert_eq!(waits.moves(), [a_move("shop", "srv_2", MovePhase::Cancelled)]);
    let log = waits.world.log();
    let stopped = "memory: stopped moving shop's production to srv_2: it stays on srv_1 (";
    assert!(matches!(&log[..], [first, last] if first == MOVING && last.starts_with(stopped)), "{log:?}");
    waits.deploys("shop", "main");
    assert!(waits.turn(), "a new deploy may try srv_2 again");
    assert_eq!(waits.under_way().to.as_str(), "srv_2");
}
