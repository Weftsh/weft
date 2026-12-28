//! What is booked to even servers out held to the model (`specs/tla/Autoscaler.tla`, decision 0246): a decision is made on
//! one state of the pool and applied to another, as when another control plane, a person or a deploy got in between.

use weft_domain::autoscale::decide;
use weft_domain::{Move, MoveCause, MoveEvent, MoveId, MovePhase, Pool, ServerLabel};
use weft_ports::{DeploymentStore, MoveStore};

use super::*;
use crate::pool::{Waiting, pool_of};
use crate::pool_load::{Minutes, add_loads};

const SPEC: &str = include_str!("../../../specs/tla/Autoscaler.tla");

/// The rule as it is asked again when a decision is applied, word for word: `State::may_even` is these lines in Rust, so a
/// change to them has to come here as well.
const RULE: [&str; 10] = [
    "Apart(s, t) == 100 * Held(s) * Room[t] >= 100 * Held(t) * Room[s] + 30 * Room[s] * Room[t]",
    "NotTooFar(s, t) == (Held(t) + 1) * Room[s] + Room[t] <= Held(s) * Room[t]",
    "/\\ where[a] = s /\\ srv[s] = \"active\" /\\ srv[t] = \"active\" /\\ t # s /\\ Takes(t, a)",
    "/\\ Held(t) < Room[t]",
    "ELSE Apart(s, t) /\\ NotTooFar(s, t)",
    "MayEvenButOnly(a, s, t) == Evens(a, s, t) /\\ a \\notin rested /\\ \\A b \\in Apps : booked[b] = None",
    "MayEven(a, s, t) == MayEvenButOnly(a, s, t) /\\ a \\notin only",
    "[] d.kind = \"even\" -> MayEvenButOnly(d.app, d.target, d.to)",
    "[] d.kind \\in {\"relieve\", \"even\"} -> d.app \\notin only",
    "/\\ booked' = IF moves THEN [booked EXCEPT ![d.app] = d.to] ELSE booked",
];

const SERVERS: [&str; 3] = ["srv_1", "srv_2", "srv_own"];
const APPS: [&str; 3] = ["prj_1", "prj_2", "prj_3"];

/// A state of the model, by the places of its servers and apps in the lists above. No app rests, none came from a
/// folder and no move is booked before a decision is made.
#[derive(Debug, Clone, Default)]
struct State {
    room: [u64; 3],
    active: [bool; 3],
    takes: [bool; 3],
    /// Each app's server; `None` while it waits.
    place: [Option<usize>; 3],
    booked: [Option<usize>; 3],
    rested: [bool; 3],
    only: [bool; 3],
}

impl State {
    /// The state whose choices are the digits of `n`, or `None` once there are no more.
    fn nth(mut n: usize) -> Option<Self> {
        let mut digit = |base: usize| {
            let digit = n % base;
            n /= base;
            digit
        };
        let room = [2, 4, if digit(2) == 0 { 2 } else { 4 }];
        let takes = [(); 3].map(|()| digit(2) == 0);
        let place = [(); 3].map(|()| Some(digit(4)).filter(|s| *s < 3));
        (n == 0).then_some(Self { room, active: [true; 3], takes, place, ..Self::default() })
    }

    fn held(&self, s: usize) -> u64 {
        let on = |a: &usize| self.place[*a] == Some(s) || self.booked[*a] == Some(s);
        (0..3).filter(on).map(|_| 1).sum()
    }

    /// The model's `MayEven(a, s, t)`.
    fn may_even(&self, a: usize, s: usize, t: usize) -> bool {
        let (held_s, held_t, room_s, room_t) = (self.held(s), self.held(t), self.room[s], self.room[t]);
        let apart = 100 * held_s * room_t >= 100 * held_t * room_s + 30 * room_s * room_t;
        let not_too_far = (held_t + 1) * room_s + room_t <= held_s * room_t;
        let evens = self.place[a] == Some(s) && self.active[s] && self.active[t] && t != s && self.takes[t];
        let none_booked = self.booked.iter().all(Option::is_none);
        evens && held_t < room_t && apart && not_too_far && !self.rested[a] && !self.only[a] && none_booked
    }
}

/// What gets in between a decision and its booking: a step of the model that changes the pool.
#[derive(Debug, Clone, Copy)]
enum Between {
    Nothing,
    /// `Place`: a waiting app is deployed.
    Place(usize, usize),
    /// `Deploy`: an app is deployed again, from a folder, and the team has no bucket.
    Deploy(usize),
    /// `Label`: a person has a server take productions, or take them no more.
    Label(usize),
    /// `Apply` of a drain.
    Drain(usize),
    /// `Apply` of another instance's move of an app to a server, and the steps it has taken since.
    Moves(usize, usize, &'static [MoveEvent]),
}

fn all_between() -> Vec<Between> {
    use MoveEvent::{Cancel, End, Stage, Start, Switch};
    let pairs = || (0..3).flat_map(|a| (0..3).map(move |s| (a, s)));
    let steps: [&[MoveEvent]; 3] = [&[], &[Cancel], &[Stage, Switch, Start, End]];
    let mut all = vec![Between::Nothing];
    all.extend((0..3).flat_map(|s| [Between::Label(s), Between::Drain(s), Between::Deploy(s)]));
    all.extend(pairs().map(|(a, s)| Between::Place(a, s)));
    all.extend(steps.iter().flat_map(|steps| pairs().map(move |(a, s)| Between::Moves(a, s, steps))));
    all
}

impl World {
    /// The team's servers and apps as `state` has them: an app of size one is a production of 512 MB.
    fn like(state: &State) -> Self {
        let world = Self::new(512, "3", ScalingMode::On);
        for (s, server) in SERVERS.iter().enumerate() {
            let memory_mb = Some(state.room[s] * 512);
            let report = AgentReport { cpus: Some(2), ..AgentReport::new("0.1.0", memory_mb) };
            block_on(world.servers.seen(&id(server), &world.team, &report, world.clock.now())).unwrap();
            world.takes(s, state.takes[s]);
        }
        for (a, place) in state.place.iter().enumerate() {
            place.iter().for_each(|s| world.put(a, *s));
        }
        world
    }

    fn takes(&self, s: usize, productions: bool) {
        let labels = ServerLabel::parse_set(if productions { "prod" } else { "build" }).unwrap();
        assert!(block_on(self.servers.label(&self.team, &id(SERVERS[s]), labels)).unwrap());
    }

    fn put(&self, a: usize, s: usize) {
        let placement = Placement {
            project: ProjectId::parse(APPS[a]).unwrap(),
            environment: EnvTarget::Production,
            server: id(SERVERS[s]),
            memory_mb: 512,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
    }

    /// The pool as a look reads it.
    fn pool(&self) -> Pool {
        let records = block_on(self.servers.list(&self.team)).unwrap();
        let whereabouts = block_on(self.autoscaling().moving().whereabouts()).unwrap();
        let (policy, now) = (ScalingPolicy::default(), self.clock.now());
        let mut pool = pool_of(3, &[], &records, &whereabouts, None, Waiting::default(), now);
        add_loads(&mut pool, &records, &whereabouts, &Minutes::default(), &policy, now);
        pool
    }

    fn happens(&self, between: Between, state: &State) {
        match between {
            Between::Place(a, s) if state.place[a].is_none() && state.takes[s] => self.put(a, s),
            Between::Deploy(a) if state.place[a].is_some() => self.folder_deployed(APPS[a]),
            Between::Nothing | Between::Place(..) | Between::Deploy(_) => {}
            Between::Label(s) => self.takes(s, !state.takes[s]),
            Between::Drain(s) => {
                let server = id(SERVERS[s]);
                block_on(self.servers.stand(&server, Standing::Active, Standing::Draining, true)).unwrap();
            }
            Between::Moves(a, s, steps) => {
                let Some(from) = state.place[a] else { return };
                let theirs = Move {
                    id: MoveId::parse("mov_theirs").unwrap(),
                    team: self.team.clone(),
                    project: ProjectId::parse(APPS[a]).unwrap(),
                    environment: EnvTarget::Production,
                    from: id(SERVERS[from]),
                    to: id(SERVERS[s]),
                    memory_mb: 512,
                    phase: MovePhase::Booked,
                    cause: MoveCause::Autoscaler,
                    booked_at: self.clock.now(),
                    changed_at: self.clock.now(),
                    names_at: None,
                    led_at: None,
                    why: None,
                };
                let id = theirs.id.clone();
                if from != s && block_on(self.servers.book(theirs)).unwrap() {
                    for event in steps {
                        assert!(block_on(self.servers.advance(&id, *event, self.clock.now(), None)).unwrap());
                    }
                }
            }
        }
    }

    /// The model's state as the stores have it now.
    fn state(&self) -> State {
        let records = block_on(self.servers.list(&self.team)).unwrap();
        let of = |s: usize| records.iter().find(|r| r.id == id(SERVERS[s])).unwrap();
        let place = |server: &ServerId| SERVERS.iter().position(|s| *s == server.as_str());
        let placements = block_on(self.servers.placements()).unwrap();
        let last = [0, 1, 2].map(|a: usize| {
            let project = ProjectId::parse(APPS[a]).unwrap();
            block_on(self.servers.last_move(&project, EnvTarget::Production)).unwrap()
        });
        State {
            room: [0, 1, 2].map(|s| of(s).memory_mb.unwrap() / 512),
            active: [0, 1, 2].map(|s| of(s).standing == Standing::Active),
            takes: [0, 1, 2].map(|s| of(s).labels.contains(&ServerLabel::parse("prod").unwrap())),
            place: [0, 1, 2].map(|a: usize| {
                placements.iter().find(|p| p.project.as_str() == APPS[a]).and_then(|p| place(&p.server))
            }),
            booked: last
                .each_ref()
                .map(|m| m.as_ref().filter(|m| m.phase.holds_room()).and_then(|m| place(&m.to))),
            only: APPS.map(|app| {
                let project = ProjectId::parse(app).unwrap();
                block_on(self.deployments.revisions(&project)).unwrap().iter().any(|r| r.commit.is_none())
            }),
            rested: last.each_ref().map(|m| m.as_ref().is_some_and(|m| !m.phase.in_flight())),
        }
    }
}

/// Whatever gets in between, what is booked is a step the model takes (`Apply`): the move is still allowed by the pool as it
/// is then. With nothing in between it is booked. Booked without looking again it is not so, as
/// `AutoscalerMC.must-fail-even-unchecked.cfg` says.
#[test]
fn books_only_what_the_model_allows_as_it_is_applied_whatever_came_in_between() {
    for line in RULE {
        assert!(
            SPEC.contains(line),
            "the model's rule changed, and this test holds the code to the old one: {line}"
        );
    }
    let place = |of: &[&str], id: &str| of.iter().position(|known| *known == id).unwrap();
    let (mut booked, mut refused, mut wrong_unchecked) = (0, 0, 0);
    for state in (0..).map_while(State::nth) {
        let policy = ScalingPolicy::default();
        let pool = World::like(&state).pool();
        let decision = decide(&policy, &pool, None, Timestamp::from_millis(1_000_000));
        let Scaling::Even { from, to, project, environment } = &decision else { continue };
        let (a, s, t) =
            (place(&APPS, project.as_str()), place(&SERVERS, from.as_str()), place(&SERVERS, to.as_str()));
        assert!(state.may_even(a, s, t), "{decision:?} in {state:?}");
        for between in all_between() {
            let world = World::like(&state);
            world.happens(between, &state);
            let allowed = world.state().may_even(a, s, t);
            let done = block_on(world.autoscaling().even(&decision, &pool)).unwrap().is_some();
            assert!(allowed || !done, "{decision:?} booked after {between:?} in {state:?}");
            assert!(done || !matches!(between, Between::Nothing), "{decision:?} refused in {state:?}");
            booked += usize::from(done);
            refused += usize::from(!allowed);
            if !allowed {
                let moving = world.autoscaling();
                let unchecked =
                    block_on(moving.moving().relieve(from, to, project, *environment, &moving.builds(), ""))
                        .unwrap();
                wrong_unchecked += usize::from(unchecked.is_some());
            }
        }
    }
    assert!(booked > 100 && refused > 100, "{booked} booked, {refused} not allowed any more");
    assert!(wrong_unchecked > 100, "{wrong_unchecked} booked wrongly without looking again");
}
