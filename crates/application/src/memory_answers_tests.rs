//! What a deploy that waits for memory says and what the loop does are one answer: each that the rule can give is taken
//! through both, and through a dry run of the same deploy.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{Arch, Spread, SpreadPhase};
use weft_ports::JobQueue;

use super::*;
use crate::memory_answers::{MemoryAnswers, ShortApp};
use crate::pinned::pinned_productions;
use crate::placing::{Placing, WhereTo};
use crate::waiting::Queue;

const SHORT: &str = "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB: ";
const NO_ROOM: &str = "shop needs 2048 MB, which srv_1 has no room for, and ";
const MOVES: &str = "it moves to srv_2 first";

/// Its name, what happens before anybody asks, the words the sentence begins with and those it goes on with, and the
/// server the loop books its move to.
type Case<'a> = (&'a str, fn(&mut Waits), &'a str, &'a str, Option<&'a str>);

impl Waits {
    fn says_of(&self, to: &WhereTo, short: &ShortApp) -> String {
        let (world, ids) = (&self.world, [self.project("shop").id]);
        let answers = MemoryAnswers {
            team: &world.team,
            to,
            servers: &world.servers,
            builds: &world.builds(),
            pinned: &block_on(pinned_productions(&world.domains, &ids, false)).unwrap(),
            down: &block_on(self.abuse.taken_down_of(&ids)).unwrap(),
            now: world.clock.now(),
        };
        block_on(answers.said(short, None)).unwrap()
    }

    /// What shop's deploy says in a list, by a queue read as a list reads it.
    fn listed(&self) -> String {
        let (world, now) = (&self.world, self.world.clock.now());
        let ours = block_on(world.projects.list(&world.team)).unwrap();
        let ids: Vec<_> = ours.iter().map(|project| project.id.clone()).collect();
        let waiting = block_on(self.jobs.waiting(&ids, now)).unwrap();
        let queue = Queue {
            building: waiting.iter().map(|job| job.kind.revision().clone()).collect(),
            waiting,
            leased: Vec::new(),
            prebuilds: BTreeMap::new(),
            unrouted: BTreeSet::new(),
            now,
        };
        let placing = Placing { servers: &world.servers, clock: &world.clock };
        let to = block_on(placing.where_to(&world.team, &ours)).unwrap();
        let to = block_on(to.deciding(&queue, &world.servers)).unwrap();
        let short = to.short_apps(&queue);
        assert_eq!(short.len(), 1, "{short:?}");
        self.says_of(&to, &short[0])
    }

    /// What a dry run of the same deploy says.
    fn dry_run(&self) -> String {
        let ours = block_on(self.world.projects.list(&self.world.team)).unwrap();
        let plan = block_on(self.builds().plan(&self.project("shop"), "main", None, &ours)).unwrap();
        self.says_of(&plan.to, &plan.short.unwrap())
    }

    fn stands(&self, id: &str, to: Standing) {
        assert!(block_on(self.world.servers.stand(&server(id), Standing::Active, to, false)).unwrap());
    }

    fn hears(&self, id: &str, takes_memory: bool, arch: Option<Arch>) {
        let report = AgentReport { takes_memory, arch, ..AgentReport::new("0.1.0", Some(4096)) };
        let now = self.world.clock.now();
        block_on(self.world.servers.seen(&server(id), &self.world.team, &report, now)).unwrap();
    }

    fn spreads_to_srv_2(&self) {
        let spread = Spread {
            team: self.world.team.clone(),
            project: self.project("shop").id,
            server: server("srv_2"),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: self.world.clock.now(),
            left_at: None,
        };
        assert!(block_on(self.world.servers.spread(spread, Timestamp::from_millis(0))).unwrap());
    }

    fn blog_moves_off_srv_1(&self) {
        self.runs_live("blog", Some("a"));
        let (blog, builds) = (self.project("blog").id, self.world.builds());
        let (from, to, moving) = (server("srv_1"), server("srv_3"), self.world.moving());
        block_on(moving.relieve(&from, &to, &blog, EnvTarget::Production, &builds, "")).unwrap().unwrap();
    }

    /// It runs there, and srv_1 forwards.
    fn shop_moves_to_srv_2(&self) {
        assert!(self.turn());
        let shop = self.under_way().id;
        for (from, step) in
            [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
        {
            assert!(self.world.report(from, &shop, step));
        }
    }
}

fn says_what_the_loop_does(cases: &[Case]) {
    for (case, before, begins, goes_on, books) in cases {
        let mut waits = short();
        waits.deploys("shop", "main");
        before(&mut waits);
        let (listed, dry_run) = (waits.listed(), waits.dry_run());
        assert!(listed.starts_with(&format!("{begins}{goes_on}")), "{case}: {listed}");
        // One made now passes by no server that cancelled a move for the one that waits.
        let expected = if case.contains("cancelled") { format!("{SHORT}{MOVES}") } else { listed };
        assert_eq!(dry_run, expected, "{case}");
        let booked = waits.makes_room(&waits.world.ids).then(|| waits.under_way().to);
        assert_eq!(booked.as_ref().map(ServerId::as_str), *books, "{case}");
    }
}

#[test]
fn a_deploy_says_what_the_loop_does_with_an_app_that_stays_whatever_room_there_is() {
    says_what_the_loop_does(&[
        (
            "it is on its way",
            |w| assert!(w.turn()),
            "",
            "shop is moving to srv_2, which has room for its 2048 MB: the deploy starts once it is there",
            None,
        ),
        (
            "its server is in another's move",
            |w| {
                w.blog_moves_off_srv_1();
                w.has("srv_1", 1712);
            },
            SHORT,
            "it moves once the move under way is over",
            None,
        ),
        (
            "taken down",
            |w| {
                let (by, at) = (TakenDownBy::Operator, w.world.clock.now());
                let down = Takedown { project: w.project("shop").id, by, reason: "phishing".to_owned(), at };
                block_on(w.abuse.take_down(&down)).unwrap();
            },
            "shop was taken down by this control plane's operator: phishing. ",
            "Its names are out of DNS",
            None,
        ),
        (
            "pinned",
            |w| {
                let apex = CustomDomain::parse("shop.example", &[]).unwrap();
                block_on(w.world.domains.add(&w.project("shop").id, &apex)).unwrap();
            },
            NO_ROOM,
            "it has a custom domain that reaches it by srv_1's address (shop.example)",
            None,
        ),
        ("a folder", |w| w.goes_live("shop", None), NO_ROOM, "no other server can get its build", None),
        (
            "a folder, and the bucket cannot be read",
            |w| {
                w.goes_live("shop", None);
                w.world.bucket = InBucket::Unknown;
            },
            SHORT,
            "lower its memory, or make room there",
            None,
        ),
        (
            "its server drains",
            |w| w.stands("srv_1", Standing::Draining),
            SHORT,
            "srv_1 is being drained, so the deploy is looked at again where the drain moves shop",
            None,
        ),
    ]);
}

#[test]
fn a_deploy_says_what_the_loop_does_with_an_app_by_the_room_other_servers_have() {
    says_what_the_loop_does(&[
        ("it goes", |_| {}, SHORT, MOVES, Some("srv_2")),
        (
            "every server with room cancelled",
            |w| {
                w.world.runs("docs", "srv_3");
                assert!(w.turn());
                w.cannot_stage();
            },
            NO_ROOM,
            "it could not move to srv_2 (srv_2 could not stage its build: no disk): deploy it again",
            None,
        ),
        (
            "older agents",
            |w| ["srv_2", "srv_3"].iter().for_each(|id| w.hears(id, false, None)),
            "shop needs 2048 MB, and ",
            "the servers with that much free, srv_2 and srv_3, have agents from before",
            None,
        ),
        (
            "another kind of processor",
            |w| {
                w.world.runs("docs", "srv_3");
                w.hears("srv_2", true, Some(Arch::Aarch64));
                let report = AgentReport {
                    takes_memory: true,
                    arch: Some(Arch::X86_64),
                    ..AgentReport::new("0.1.0", Some(1200))
                };
                let now = w.world.clock.now();
                block_on(w.world.servers.seen(&server("srv_1"), &w.world.team, &report, now)).unwrap();
                w.has("srv_3", 1024);
            },
            "shop needs 2048 MB, and ",
            "the only server with that much free, srv_2, has another kind of processor than srv_1",
            None,
        ),
        (
            "a spread of it",
            |w| {
                w.world.runs("docs", "srv_3");
                w.spreads_to_srv_2();
            },
            "shop needs 2048 MB, and ",
            "the only server with that much free, srv_2, already runs part of it",
            None,
        ),
        (
            "no room",
            |w| [("srv_2", 700), ("srv_3", 600)].iter().for_each(|(id, mb)| w.has(id, *mb)),
            "shop needs 2048 MB, and ",
            "no server has that much free (the most is 700 MB on srv_2): lower its memory",
            None,
        ),
        (
            "no other server",
            |w| ["srv_2", "srv_3"].iter().for_each(|id| w.stands(id, Standing::Draining)),
            "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB, and ",
            "no other server takes it: lower its memory, or connect a server",
            None,
        ),
    ]);
}

/// Decision 2005: that it moves once a move is over is said only where some server would hold it then.
#[test]
fn a_deploy_says_during_a_move_whether_any_server_will_have_the_room_once_that_is_over() {
    says_what_the_loop_does(&[
        (
            "another's move, and no server has room",
            |w| {
                w.blog_moves_off_srv_1();
                [("srv_1", 1712), ("srv_2", 700), ("srv_3", 600)].iter().for_each(|(id, mb)| w.has(id, *mb));
            },
            "shop needs 2048 MB, and ",
            "no server has that much free (the most is 700 MB on srv_2): lower its memory, or connect a server",
            None,
        ),
        (
            "another's move, which makes the room on its own server",
            |w| {
                w.blog_moves_off_srv_1();
                [("srv_1", 2048), ("srv_2", 700), ("srv_3", 600)].iter().for_each(|(id, mb)| w.has(id, *mb));
            },
            "shop needs 2048 MB, and srv_1, where it runs, has room for 1536 MB: ",
            "it moves once the move under way is over",
            None,
        ),
        (
            "it has moved, the server it left forwards, and no server has room",
            |w| {
                w.shop_moves_to_srv_2();
                w.says("shop", "9000");
            },
            "shop needs 9000 MB, and ",
            "no server has that much free (the most is 2048 MB on srv_3): lower its memory, or connect a server",
            None,
        ),
        (
            "it has moved, the server it left forwards, and another has room",
            |w| {
                w.shop_moves_to_srv_2();
                w.says("shop", "9000");
                w.has("srv_3", 9000);
            },
            "shop needs 9000 MB, and srv_2, where it runs, has room for 8192 MB: ",
            "it moves once the move under way is over",
            None,
        ),
        (
            "it is on its way with less than its project says since, which no server has",
            |w| {
                assert!(w.turn());
                w.says("shop", "9000");
            },
            "shop needs 9000 MB, and ",
            "no server has that much free (the most is 8192 MB on srv_2): lower its memory, or connect a server",
            None,
        ),
        (
            "it is on its way with less than its project says since, which that server has",
            |w| {
                assert!(w.turn());
                w.says("shop", "8192");
            },
            "shop needs 8192 MB, and srv_1, where it runs, has room for 1200 MB: ",
            "it moves once the move under way is over",
            None,
        ),
    ]);
}

#[test]
fn an_older_deploy_that_waits_says_what_becomes_of_the_app_as_the_newest_does() {
    let waits = short();
    waits.world.runs("docs", "srv_3");
    waits.deploys("shop", "main");
    assert!(waits.turn());
    waits.cannot_stage();
    assert!(waits.listed().contains("it could not move to srv_2"));
    waits.deploys("shop", "main");
    assert_eq!(
        waits.listed(),
        format!("{SHORT}{MOVES}"),
        "the loop asks for the newest, which passes none by"
    );
    assert!(waits.makes_room(&waits.world.ids));
}
