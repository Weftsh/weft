//! What a look makes of servers whose agents are quiet: whose routers it asks, and who holds the address then.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::task::Poll;

use weft_domain::{Found, ServerLabel};
use weft_ports::UptimeProbe;

use super::*;
use crate::edge_choosing::{Answers, EdgeRows, Look, ask_routers};

/// The routers of the team's servers: those of `answering` answer, any other is waited for in vain.
#[derive(Default)]
pub(super) struct Routers {
    answering: Mutex<BTreeSet<String>>,
    asked: Mutex<Vec<String>>,
    /// How many must be asked before any answers or is given up on: all of them, where they are asked side by side.
    together: Mutex<usize>,
}

impl Routers {
    fn asked(&self) -> Vec<String> {
        let mut asked = std::mem::take(&mut *self.asked.lock().unwrap());
        asked.sort();
        asked
    }
}

impl UptimeProbe for Routers {
    async fn check(&self, url: &str) -> Found {
        self.asked.lock().unwrap().push(url.to_owned());
        let (mut polls, together) = (0, *self.together.lock().unwrap());
        std::future::poll_fn(|_| {
            polls += 1;
            assert!(polls < 1_000, "each router is asked only once the one before it is given up on");
            if self.asked.lock().unwrap().len() < together { Poll::Pending } else { Poll::Ready(()) }
        })
        .await;
        if self.answering.lock().unwrap().contains(url) {
            Found::Answered { status: 404, took_ms: 4 }
        } else {
            Found::Failed { why: "no answer within 10 s".to_owned(), took_ms: 10_000 }
        }
    }
}

fn url(nth: usize) -> String {
    format!("http://198.51.100.{nth}/")
}

impl World {
    /// The first half of a look, as the loop takes it.
    pub(super) fn choose(&self) -> Vec<Activity> {
        self.choose_asking(&self.routers)
    }

    /// The team's rows as a pass reads them, unless its edge is off.
    fn rows(&self) -> Option<EdgeRows> {
        block_on(EdgeRows::all(&self.servers, &self.clouds, &self.clock)).unwrap().pop()
    }

    fn choose_asking(&self, probe: &impl UptimeProbe) -> Vec<Activity> {
        self.rows().map(|read| self.choose_by(read, probe)).unwrap_or_default()
    }

    fn choose_by(&self, read: EdgeRows, probe: &impl UptimeProbe) -> Vec<Activity> {
        let (edge, look) = (self.edge(), Look::of(read, self.started));
        if !look.asks() {
            return block_on(edge.choose(&look, &Answers::new())).unwrap();
        }
        let edge = &edge;
        let looks = [look];
        let chosen =
            ask_routers(probe, &looks, |look, answers| async move { edge.choose(look, &answers).await });
        block_on(chosen).into_iter().flat_map(Result::unwrap).collect()
    }

    /// Edge mode on with three servers, the roomiest first, each saying it is reached at 198.51.100.N.
    fn reached() -> Self {
        let world = Self::new(&[8192, 4096, 2048]);
        world.call(&[0, 1, 2]);
        world.enable().unwrap();
        world
    }

    fn call(&self, servers: &[usize]) {
        for &nth in servers {
            self.says(nth, |report| report);
        }
    }

    fn says(&self, nth: usize, change: impl Fn(AgentReport) -> AgentReport) {
        let report = AgentReport {
            edge_ready: true,
            edge_address: self.has_its_part(nth),
            address: Some(IpAddr::from([198, 51, 100, u8::try_from(nth).unwrap()])),
            ..AgentReport::new("0.1.0", Some([8192, 4096, 2048][nth]))
        };
        block_on(self.servers.seen(&self.id(nth), &self.team, &change(report), self.clock.now())).unwrap();
    }

    /// What an agent that has fetched the last table says of it, unless the test says it has not (`untold`).
    fn has_its_part(&self, nth: usize) -> Option<IpAddr> {
        let edge = block_on(self.edge().get()).unwrap().filter(EdgeRecord::on)?;
        (!self.untold.contains(&nth)).then_some(edge.address)
    }

    /// So many seconds later, `calling` having called just now.
    fn later(&self, seconds: u64, calling: &[usize]) -> &Self {
        self.clock.advance(Duration::from_secs(seconds));
        self.call(calling);
        self
    }

    fn drain(&self, nth: usize) {
        let id = self.id(nth);
        assert!(block_on(self.servers.stand(&id, Standing::Active, Standing::Draining, false)).unwrap());
    }

    /// From now on these routers answer, and no other.
    fn answer(&self, routers: &[usize]) -> &Self {
        *self.routers.answering.lock().unwrap() = routers.iter().map(|&nth| url(nth)).collect();
        self
    }

    /// The holder and the standby after a pass, by their place among the servers, the address being routed to the holder.
    fn passed(&self) -> (Option<usize>, Option<usize>) {
        self.pass();
        let place = |id: Option<ServerId>| id.map(|id| self.made().iter().position(|m| m.id == id).unwrap());
        let (holder, standby) = self.pair();
        assert!(holder.is_none() || holder == self.routed_to(), "the address is routed to its holder");
        (place(holder), place(standby))
    }

    fn last_said(&self) -> String {
        block_on(self.activity.recent_by(&self.team, EDGE, 1)).unwrap().remove(0).what
    }
}

#[test]
fn a_quiet_holder_whose_router_answers_keeps_the_address_for_five_minutes() {
    let world = World::reached();
    world.answer(&[0]).later(59, &[1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)));
    assert_eq!(world.routers.asked(), Vec::<String>::new(), "its agent is not quiet yet");
    let enabled = world.last_said();
    world.later(1, &[1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)));
    assert_eq!(world.routers.asked(), [url(0)], "the holder's alone");
    world.later(239, &[1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)));
    assert_eq!(world.last_said(), enabled, "nothing is said while the address stays");
    world.routers.asked();
    world.later(1, &[1, 2]);
    assert_eq!(world.passed(), (Some(1), Some(2)), "its table is five minutes old");
    assert_eq!(world.routers.asked(), Vec::<String>::new(), "whatever it would answer");
    let (old, new) = (world.id(0), world.id(1));
    assert_eq!(
        world.last_said(),
        format!(
            "{new} took the edge address 95.217.0.50 from {old}: {old}'s agent has not called for 5 minutes"
        )
    );
}

#[test]
fn a_quiet_holder_whose_router_does_not_answer_is_replaced_on_the_same_pass() {
    let world = World::reached();
    world.later(60, &[1, 2]);
    assert_eq!(world.passed(), (Some(1), Some(2)));
    let (old, new) = (world.id(0), world.id(1));
    assert_eq!(
        world.last_said(),
        format!(
            "{new} took the edge address 95.217.0.50 from {old}: {old} went offline and its router was not reached"
        )
    );
}

/// Each would answer if it were asked, and none is.
#[test]
fn a_holder_that_failed_otherwise_is_replaced_at_once_whatever_its_router_answers() {
    let replaced = |what: &str, quiet: bool, happens: &dyn Fn(&World)| {
        let world = World::reached();
        world.answer(&[0]).later(if quiet { 60 } else { 5 }, &[1, 2]);
        happens(&world);
        assert_eq!(world.passed(), (Some(1), Some(2)), "{what}, quiet: {quiet}");
        assert_eq!(world.routers.asked(), Vec::<String>::new(), "{what}, quiet: {quiet}");
    };
    replaced("its router is down", false, &|world| {
        world.says(0, |report| AgentReport { router_down: true, ..report });
    });
    for quiet in [false, true] {
        replaced("it drains", quiet, &|world| {
            world.drain(0);
        });
        replaced("it takes production no more", quiet, &|world| {
            let previews = ServerLabel::parse_set("preview").unwrap();
            assert!(block_on(world.servers.label(&world.team, &world.id(0), previews)).unwrap());
        });
    }
}

#[test]
fn a_quiet_holder_that_never_said_where_it_is_reached_is_judged_by_its_agent_alone() {
    let world = World::reached();
    world.says(0, |report| AgentReport { address: None, ..report });
    world.answer(&[0, 1, 2]).later(60, &[1, 2]);
    assert_eq!(world.passed(), (Some(1), Some(2)));
    assert_eq!(world.routers.asked(), Vec::<String>::new());
    let said = world.last_said();
    assert!(said.ends_with(&format!("{} went offline", world.id(0))), "{said}");
}

#[test]
fn while_no_agent_calls_the_address_goes_to_whichever_servers_router_answers() {
    let world = World::reached();
    *world.routers.together.lock().unwrap() = 3;
    world.answer(&[2]).later(600, &[]);
    assert_eq!(world.passed(), (Some(2), None), "the third, neither holder nor standby before");
    assert!(block_on(world.edge().get()).unwrap().unwrap().has_names(), "the names stay at the address");
    assert_eq!(world.routers.asked(), [url(0), url(1), url(2)], "side by side");
    world.answer(&[0, 1, 2]);
    assert_eq!(
        world.passed(),
        (Some(2), None),
        "a holder that answers is left alone, however long it is quiet"
    );
    world.routers.asked();
    world.answer(&[]);
    assert_eq!(world.passed(), (None, None), "nobody answers");
    world.routers.asked();
    world.answer(&[1]);
    assert_eq!(world.passed(), (Some(1), None), "one that answers again");
    world.later(5, &[0]);
    assert_eq!(world.passed(), (Some(0), None), "one whose agent calls");
}

#[test]
fn while_no_agent_calls_the_standby_comes_before_the_others() {
    let world = World::reached();
    let edge = block_on(world.edge().get()).unwrap().unwrap();
    let (holder, standby) = (world.id(0), world.id(2));
    let named = world.servers.choose_edge(&world.team, edge.revision, Some(&holder), Some(&standby));
    assert!(matches!(block_on(named), Ok(EdgeWritten::Done(_))));
    world.answer(&[1, 2]).later(600, &[]);
    assert_eq!(world.passed(), (Some(2), None), "the second has more room");
}

/// A server that could not hold the address if its agent called is not one that is only quiet.
#[test]
fn while_no_agent_calls_a_server_unfit_for_another_reason_is_never_asked() {
    let world = World::reached();
    world.says(1, |report| AgentReport { edge_ready: false, ..report });
    world.drain(2);
    world.answer(&[1, 2]).later(600, &[]);
    assert_eq!(world.passed(), (None, None));
    assert_eq!(world.routers.asked(), [url(0)]);
}

/// Another control plane that gives the address to the third server while this one waits for the holder's router.
struct Meanwhile<'a>(&'a World);

impl UptimeProbe for Meanwhile<'_> {
    async fn check(&self, _: &str) -> Found {
        let Self(world) = self;
        let edge = world.edge().get().await.unwrap().unwrap();
        let third = world.id(2);
        let written = world.servers.choose_edge(&world.team, edge.revision, Some(&third), None).await;
        assert!(matches!(written, Ok(EdgeWritten::Done(_))), "nothing is held while a router is asked");
        Found::Failed { why: "no answer within 10 s".to_owned(), took_ms: 10_000 }
    }
}

#[test]
fn a_record_that_changed_while_a_router_was_asked_is_left_as_it_is() {
    let world = World::reached();
    world.later(60, &[1, 2]);
    assert_eq!(world.choose_asking(&Meanwhile(&world)), [], "nothing is said of what was not written");
    assert_eq!(world.pair(), (Some(world.id(2)), None), "not the standby, by what was read before");
}

/// A clock at which the holder begins to drain the moment it is read.
struct DrainsAsItIsRead<'a>(&'a World);

impl Clock for DrainsAsItIsRead<'_> {
    fn now(&self) -> Timestamp {
        self.0.drain(0);
        self.0.clock.now()
    }
}

#[test]
fn servers_are_judged_by_the_moment_before_they_were_read_however_long_the_pass_takes() {
    let world = World::reached();
    let read = world.rows().unwrap();
    world.later(600, &[1, 2]);
    assert_eq!(world.choose_by(read, &world.routers), [], "it called just before it was read");
    assert_eq!(world.routers.asked(), Vec::<String>::new());

    let clock = DrainsAsItIsRead(&world);
    let read = block_on(EdgeRows::all(&world.servers, &world.clouds, &clock)).unwrap().remove(0);
    world.choose_by(read, &world.routers);
    assert_eq!(world.pair().0, Some(world.id(1)), "the clock is read before the rows, and once");
}

#[test]
fn an_edge_that_changed_since_the_pass_read_it_is_left_to_the_next_pass() {
    let world = World::reached();
    world.drain(0);
    let read = world.rows().unwrap();
    let (edge, third) = (block_on(world.edge().get()).unwrap().unwrap(), world.id(2));
    let written = world.servers.choose_edge(&world.team, edge.revision, Some(&third), None);
    assert!(matches!(block_on(written), Ok(EdgeWritten::Done(_))));
    assert_eq!(world.choose_by(read, &world.routers), []);
    assert_eq!(world.pair(), (Some(third.clone()), None), "as it was written meanwhile");
    world.choose();
    assert_eq!(world.pair(), (Some(third), Some(world.id(1))));
}

#[test]
fn a_control_plane_that_has_just_started_takes_no_address_away_for_quiet() {
    let mut world = World::reached();
    world.clock.advance(Duration::from_secs(600));
    world.started = world.clock.now();
    world.later(30, &[1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)), "no agent could call for ten minutes");
    world.later(29, &[1, 2]);
    assert_eq!(world.passed(), (Some(0), Some(1)));
    assert_eq!(world.routers.asked(), Vec::<String>::new());
    world.later(1, &[1, 2]);
    assert_eq!(world.passed(), (Some(1), Some(2)), "it had a minute to call");

    world.drain(1);
    world.started = world.clock.now();
    assert_eq!(world.passed(), (Some(2), None), "one that drains is replaced in that minute too");
}

#[path = "edge_told_tests.rs"]
mod told;
