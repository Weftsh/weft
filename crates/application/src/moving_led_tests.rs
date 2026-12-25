//! When a move is led (`crate::moves_led`): by its two servers' words on their certificates, by the old one's silence, or
//! a day after it was booked.

use weft_domain::moves::LEAD_DEADLINE;
use weft_domain::{
    CustomDomain, OurDomains, ProductionAlias, Revision, RevisionStatus, SaidTls, ServerApps, ServerTls,
    failover,
};
use weft_ports::{AppStateStore, DomainStore};
use weft_testkit::deployment_store::revision;

use super::*;
use crate::moves_led::MovesLed;

const DOCS: &str = "docs.example.com";
const WWW: &str = "www.example.com";

pub(super) type Leading<'a> = MovesLed<
    'a,
    MemoryServers,
    MemoryProjects,
    MemoryDeployments,
    MemoryDomains,
    MemoryActivity,
    ManualClock,
>;

/// `host`, served with a certificate that outlasts every test here.
pub(super) fn active(host: &str) -> SaidTls {
    let not_after = Some(u64::MAX);
    SaidTls { host: host.to_owned(), state: "active".to_owned(), not_after, ..SaidTls::default() }
}

fn refused(host: &str, detail: &str) -> SaidTls {
    let (state, detail) = ("refused".to_owned(), Some(detail.to_owned()));
    SaidTls { host: host.to_owned(), state, detail, failures: Some(3), ..SaidTls::default() }
}

impl World {
    pub(super) fn leading(&self) -> Leading<'_> {
        MovesLed {
            team: &self.team,
            servers: &self.servers,
            projects: &self.projects,
            deployments: &self.deployments,
            domains: &self.domains,
            activity: &self.activity,
            ours: OurDomains { platform: "weft.test", previews: "preview.test" },
            clock: &self.clock,
        }
    }

    /// The words that count now, as the control plane gives them: said in the last three minutes, by a server whose agent
    /// is not quiet.
    pub(super) fn words(&self) -> Vec<ServerApps> {
        let now = self.clock.now();
        let since = now.minus(Duration::from_secs(3 * 60));
        let mut words = block_on(self.said.read(&self.team, since)).unwrap();
        let servers = block_on(self.servers.list(&self.team)).unwrap();
        words.retain(|word| servers.iter().any(|s| s.id == word.server && !failover::quiet(s, now)));
        words
    }

    /// Leads by `by` what waits, as the loop does.
    pub(super) fn lead(&self, by: LedBy) -> bool {
        let waiting = block_on(self.leading().waiting(None)).unwrap();
        block_on(self.leading().lead(&waiting, &self.words(), by)).unwrap()
    }

    /// `on` calls in with its word on its certificates: whether that led a move.
    pub(super) fn says(&self, on: &str, tls: Vec<SaidTls>) -> bool {
        self.connected(on, 4096);
        let said =
            ServerApps { server: server(on), at: self.clock.now(), apps: vec![], tls: ServerTls::held(tls) };
        block_on(self.said.record(&self.team, said)).unwrap();
        let waiting = block_on(self.leading().waiting(Some(&server(on)))).unwrap();
        block_on(self.leading().lead(&waiting, &self.words(), LedBy::Certificates)).unwrap()
    }

    pub(super) fn led_at(&self, id: &MoveId) -> Option<Timestamp> {
        block_on(self.servers.find_move(id)).unwrap().unwrap().led_at
    }
}

/// `pool`, with `docs` answering on `DOCS` and `WWW`, and its move from srv_1 to srv_2 switched.
pub(super) fn switched() -> (World, MoveId) {
    let world = pool();
    for domain in [DOCS, WWW] {
        let domain = CustomDomain::parse(domain, &[]).unwrap();
        block_on(world.domains.add(&ProjectId::parse("docs").unwrap(), &domain)).unwrap();
    }
    let docs = world.drain("srv_1").unwrap().moving.unwrap().id;
    assert!(world.report("srv_2", &docs, MoveStep::Staged));
    assert!(world.report("srv_1", &docs, MoveStep::Stopped));
    assert_eq!(world.led_at(&docs), None, "the switch leads nobody");
    (world, docs)
}

#[test]
fn a_move_is_led_by_the_word_that_the_new_server_has_the_last_certificate_that_was_lacking() {
    let (world, docs) = switched();
    assert!(!world.says("srv_1", vec![active(DOCS), active(WWW)]));
    assert!(!world.step(), "srv_2 has said nothing yet");
    assert!(!world.says("srv_2", vec![active(DOCS), refused(WWW, "too many orders")]));
    assert!(!world.step());
    assert_eq!(world.led_at(&docs), None);
    world.clock.advance(Duration::from_secs(20));
    assert!(world.says("srv_2", vec![active(DOCS), active(WWW)]), "in that same call");
    assert_eq!(world.led_at(&docs), Some(world.clock.now()));
    assert!(!world.says("srv_2", vec![active(DOCS), active(WWW)]), "once");
    assert!(!world.log().iter().any(|entry| entry.contains("visitors")), "{:?}", world.log());
}

#[test]
fn only_the_names_of_the_app_that_moves_are_looked_at() {
    let (world, docs) = switched();
    world.clock.advance(Duration::from_secs(60));
    world.says("srv_1", vec![active("blog.example.com")]);
    assert!(!world.lead(LedBy::Certificates));
    assert!(world.step(), "srv_1 has a certificate for another app alone");
    assert_eq!(world.led_at(&docs), Some(world.clock.now()));
}

/// Seen on real servers: a router names no host of an app it is handing over, so the last word before the switch, and
/// any by a table from before it, said nothing of `docs`, and led it to a server that had no certificate yet.
#[test]
fn a_word_from_while_the_old_server_handed_the_app_over_does_not_say_that_it_has_no_certificate() {
    let (world, docs) = switched();
    world.says("srv_1", vec![active("blog.example.com")]);
    assert!(!world.says("srv_2", vec![refused(DOCS, "no answer")]));
    world.clock.advance(Duration::from_millis(59_999));
    assert!(!world.says("srv_1", vec![active("blog.example.com")]));
    assert!(!world.step(), "it may not have read the switch yet");
    world.says("srv_1", vec![active(DOCS)]);
    world.clock.advance(Duration::from_secs(20));
    assert!(!world.step(), "it has now, and has the certificate that srv_2 lacks");
    assert_eq!(world.led_at(&docs), None);
}

/// The production's branch has a preview name too, which its one process serves: a name of production's move.
#[test]
fn production_waits_for_its_own_names_and_previews_for_theirs() {
    let (world, production) = switched();
    let project = ProjectId::parse("docs").unwrap();
    let live = revision("rev_live", "docs", RevisionStatus::Ready, 1);
    let fix = Revision {
        branch: "fix".to_owned(),
        environment: EnvTarget::Preview,
        ..revision("rev_fix", "docs", RevisionStatus::Ready, 2)
    };
    let mut alias = ProductionAlias::default();
    alias.promote(&live.id, RevisionStatus::Ready, 0).unwrap();
    block_on(world.deployments.save_alias(&project, &alias, 0)).unwrap();
    for made in [live, fix] {
        block_on(world.deployments.add_revision(made)).unwrap();
    }
    assert!(world.report("srv_2", &production, MoveStep::Running));
    let of_production = block_on(world.servers.find_move(&production)).unwrap().unwrap();
    let previews = MoveId::parse("mov_previews").unwrap();
    let environment = EnvTarget::Preview;
    let (draining, active_again) = (Standing::Draining, Standing::Active);
    assert!(block_on(world.servers.stand(&server("srv_1"), draining, active_again, false)).unwrap());
    let placed = Placement {
        project,
        environment,
        server: server("srv_1"),
        memory_mb: 256,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(placed)).unwrap();
    assert!(
        block_on(world.servers.book(Move {
            id: previews.clone(),
            environment,
            memory_mb: 256,
            ..of_production
        }))
        .unwrap()
    );
    assert!(world.report("srv_2", &previews, MoveStep::Staged));
    assert!(world.report("srv_1", &previews, MoveStep::Stopped));

    let its = "docs-docs675q.weft.test";
    let (main, branch) = ("main--docs-docs675q.preview.test", "fix--docs-docs675q.preview.test");
    world.says("srv_1", [DOCS, WWW, its, main, branch].map(active).to_vec());
    assert!(world.says("srv_2", vec![active(branch)]));
    assert_eq!((world.led_at(&production), world.led_at(&previews).is_some()), (None, true));
    for lacks in [DOCS, WWW, its, main] {
        let all = [DOCS, WWW, its, main].into_iter().filter(|name| *name != lacks);
        assert!(!world.says("srv_2", all.map(active).collect()), "{lacks} is production's");
    }
    assert!(world.says("srv_2", [DOCS, WWW, its, main].map(active).to_vec()));
}

#[test]
fn an_old_server_that_is_silent_leads_at_the_loops_next_turn_and_not_in_a_control_planes_first_minute() {
    /// What leaves srv_1 with no word that counts.
    fn quiet(world: &World) {
        world.says("srv_1", vec![active(DOCS)]);
        world.clock.advance(failover::FAIL_AFTER);
        world.connected("srv_2", 4096);
    }
    /// It says no more of certificates, and goes on calling.
    fn says_no_more(world: &World) {
        world.says("srv_1", vec![active(DOCS)]);
        world.clock.advance(Duration::from_secs(3 * 60 + 1));
        world.connected("srv_1", 2048);
    }
    type Silent = fn(&World);
    let cases: [(&str, Silent); 3] =
        [("quiet", quiet), ("says no more", says_no_more), ("never said a word", |_| {})];
    for (what, silent) in cases {
        let (world, docs) = switched();
        silent(&world);
        assert!(!world.says("srv_2", vec![]), "{what}: not by another's word");
        assert!(!world.lead(LedBy::Certificates), "{what}: every agent is quiet after an outage");
        assert_eq!(world.led_at(&docs), None);
        assert!(world.step(), "{what}");
        assert_eq!(world.led_at(&docs), Some(world.clock.now()), "{what}");
        assert!(!world.log().iter().any(|entry| entry.contains("visitors")), "{what}: nothing is said of it");
    }
}

#[test]
fn an_old_server_quiet_for_less_than_a_failover_waits_leads_nobody_on() {
    let (world, docs) = switched();
    world.says("srv_1", vec![active(DOCS)]);
    world.clock.advance(failover::FAIL_AFTER - Duration::from_millis(1));
    assert!(!world.step());
    assert_eq!(world.led_at(&docs), None);
}

/// A day after its booking, and not of its switch, `docs` is led without what srv_2 lacks: what the log says then.
fn after_a_day(srv_2: Option<&[SaidTls]>) -> String {
    let (world, docs) = switched();
    let booked = block_on(world.servers.find_move(&docs)).unwrap().unwrap().booked_at;
    let both = |world: &World| {
        world.says("srv_1", vec![active(DOCS), active(WWW)]);
        if let Some(tls) = srv_2 {
            world.says("srv_2", tls.to_vec());
        }
    };
    world.clock.advance(LEAD_DEADLINE - Duration::from_millis(1));
    both(&world);
    world.lead(LedBy::Anything);
    assert_eq!(world.led_at(&docs), None, "a day is not over");
    world.clock.advance(Duration::from_millis(1));
    assert!(
        !world.lead(LedBy::Certificates),
        "in its first minute a control plane may not have heard srv_2 yet"
    );
    // Another control plane has read the same move as waiting, and leads it after this one.
    let waiting = block_on(world.leading().waiting(None)).unwrap();
    let mut led =
        [(); 2].map(|()| block_on(world.leading().lead(&waiting, &world.words(), LedBy::Anything)).unwrap());
    led.sort_unstable();
    assert_eq!(led, [false, true], "one of the two leads it");
    assert_eq!(world.led_at(&docs), Some(booked.plus(LEAD_DEADLINE)));
    world.lead(LedBy::Anything);
    let said: Vec<String> = world.log().into_iter().filter(|entry| entry.contains("visitors")).collect();
    let [once] = said.as_slice() else { panic!("said once: {said:?}") };
    once.clone()
}

#[test]
fn a_day_after_the_booking_the_move_is_led_and_the_log_says_once_what_is_lacking() {
    let limit = "too many certificates already issued for example.com";
    assert_eq!(
        after_a_day(Some(&[active(DOCS), refused(WWW, limit)])),
        format!(
            "drain: docs's visitors go to srv_2, which has no certificate for www.example.com a day after its move \
             began ({limit})"
        )
    );
    let none = "drain: docs's visitors go to srv_2, which has no certificate for docs.example.com, www.example.com a \
                day after its move began";
    assert_eq!(
        after_a_day(Some(&[refused(DOCS, "no answer"), refused(WWW, limit)])),
        format!("{none} (docs.example.com: no answer; www.example.com: {limit})")
    );
    assert_eq!(after_a_day(Some(&[])), format!("{none} ()"), "it gave no words");
    assert_eq!(after_a_day(None), format!("{none} ()"), "it has said nothing at all");
}

#[test]
fn while_a_move_is_not_led_its_servers_take_others_and_neither_the_app_nor_the_old_server_goes() {
    let (world, docs) = switched();
    let waits = |world: &World| {
        world.says("srv_1", vec![active(DOCS)]);
        world.says("srv_2", vec![]);
        world.connected("srv_3", 2048);
        world.step();
        assert_eq!(world.led_at(&docs), None);
    };
    waits(&world);
    assert_eq!(block_on(world.servers.moving()).unwrap().len(), 1, "docs does not run on srv_2 yet");
    assert!(world.report("srv_2", &docs, MoveStep::Running));
    waits(&world);
    let shop = block_on(world.servers.moving()).unwrap().into_iter().find(|m| m.id != docs).unwrap();
    assert_eq!((shop.project.as_str(), shop.from.as_str(), shop.to.as_str()), ("shop", "srv_1", "srv_2"));
    for (from, step) in
        [("srv_2", MoveStep::Staged), ("srv_1", MoveStep::Stopped), ("srv_2", MoveStep::Running)]
    {
        assert!(world.report(from, &shop.id, step));
    }
    // Hours later nothing runs on srv_1 any more, and it forwards for docs alone.
    assert!(block_on(world.servers.names_moved(&docs, world.clock.now())).unwrap());
    assert!(block_on(world.servers.names_moved(&shop.id, world.clock.now())).unwrap());
    world.clock.advance(Duration::from_secs(6 * 60 * 60));
    waits(&world);
    world.clock.advance(Duration::from_secs(10 * 60));
    waits(&world);
    assert_eq!((world.phase(&docs), world.phase(&shop.id)), (MovePhase::Started, MovePhase::Done));
    assert!(!block_on(world.servers.retire(&server("srv_1"))).unwrap(), "it still forwards for docs");
    let of_docs = block_on(world.servers.find_move(&docs)).unwrap().unwrap();
    let again = Move {
        id: MoveId::parse("mov_again").unwrap(),
        from: of_docs.to.clone(),
        to: server("srv_3"),
        ..of_docs
    };
    assert!(!block_on(world.servers.book(again)).unwrap(), "docs is not moved again");
}

#[test]
fn a_move_that_could_not_be_led_is_led_at_the_loops_next_turn() {
    let (world, docs) = switched();
    world.servers.fail_leads(true);
    let waiting = block_on(world.leading().waiting(None)).unwrap();
    let turn = block_on(world.leading().lead(&waiting, &world.words(), LedBy::Anything));
    assert!(matches!(turn, Err(MoveError::Unavailable(_))), "{turn:?}");
    world.servers.fail_leads(false);
    assert!(world.step());
    assert_eq!(world.led_at(&docs), Some(world.clock.now()));
}

/// The names moved long ago, and yet the old server forwards for ten minutes more once visitors are led.
#[test]
fn a_move_led_late_ends_ten_minutes_after_it_was_led() {
    let (world, docs) = switched();
    assert!(world.report("srv_2", &docs, MoveStep::Running));
    assert!(block_on(world.servers.names_moved(&docs, world.clock.now())).unwrap());
    world.clock.advance(Duration::from_secs(30 * 60));
    world.step();
    world.clock.advance(Duration::from_secs(10 * 60 - 1));
    world.step();
    assert_eq!(world.phase(&docs), MovePhase::Started);
    world.clock.advance(Duration::from_secs(1));
    world.step();
    assert_eq!(world.phase(&docs), MovePhase::Done);
}

/// With no names published the loop says itself that they have moved: not while visitors are led to the old server.
#[test]
fn with_no_names_published_the_window_runs_from_the_later_of_the_switch_and_the_lead() {
    let (world, docs) = switched();
    let switched_at = world.clock.now();
    let names_at = || block_on(world.servers.find_move(&docs)).unwrap().unwrap().names_at;
    // Its loop leads nothing here, so that the test says when the move is led.
    let turn = || block_on(world.moving().step(false, &world.builds())).unwrap();
    turn();
    assert!(world.report("srv_2", &docs, MoveStep::Running));
    world.clock.advance(Duration::from_secs(20 * 60));
    turn();
    assert_eq!(names_at(), None, "twenty minutes on, and not led");
    assert!(world.lead(LedBy::Anything));
    turn();
    assert_eq!(names_at(), Some(switched_at), "the app's own names point where they did all along");
    world.clock.advance(Duration::from_secs(10 * 60 - 1));
    turn();
    assert_eq!(world.phase(&docs), MovePhase::Started, "it was led less than ten minutes ago");
    world.clock.advance(Duration::from_secs(1));
    turn();
    assert_eq!(world.phase(&docs), MovePhase::Done);
}
