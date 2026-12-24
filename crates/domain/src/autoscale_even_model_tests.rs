//! Evening out held to its model (`specs/tla/Autoscaler.tla`, decision 0246), and over any pool.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;

use super::tests::{allowed, app, applied, asked, even, holding, pool};
use super::*;
use crate::autoscale::has_spare;
use crate::connect::Arch;
use crate::placement::ServerLabel;
use EnvTarget::{Preview, Production};

const SPEC: &str = include_str!("../../../specs/tla/Autoscaler.tla");

/// The rule as the model has it, word for word: `MayEven` below is these lines in Rust, so a change to them has to come
/// here as well.
const RULE: [&str; 8] = [
    "Apart(s, t) == 100 * Held(s) * Room[t] >= 100 * Held(t) * Room[s] + 30 * Room[s] * Room[t]",
    "NotTooFar(s, t) == (Held(t) + 1) * Room[s] + Room[t] <= Held(s) * Room[t]",
    "/\\ where[a] = s /\\ srv[s] = \"active\" /\\ srv[t] = \"active\" /\\ t # s /\\ Takes(t, a)",
    "/\\ Held(t) < Room[t]",
    "ELSE Apart(s, t) /\\ NotTooFar(s, t)",
    "MayEvenButOnly(a, s, t) == Evens(a, s, t) /\\ a \\notin rested /\\ \\A b \\in Apps : booked[b] = None",
    "MayEven(a, s, t) == MayEvenButOnly(a, s, t) /\\ a \\notin only",
    "/\\ \\A b \\in Apps : MayEven(b, s, t) => Order[a] <= Order[b]",
];

const SERVERS: [&str; 3] = ["s1", "s2", "s3"];
const APPS: [&str; 3] = ["a1", "a2", "a3"];

/// One state of the model with no move booked: what it says of each server and app, by its place in the lists above.
#[derive(Debug, Clone, Copy)]
struct State {
    room: [u64; 3],
    active: [bool; 3],
    takes: [bool; 3],
    /// Each app's server; 3 is none.
    place: [usize; 3],
    rested: [bool; 3],
    /// Which has its only build on its server.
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
        // Room for two apps, where one is 50 points, or for four, where it takes two to be 30 apart; the third server is
        // as large as the one or the other.
        let room = [2, 4, if digit(2) == 0 { 2 } else { 4 }];
        let takes = [(); 3].map(|()| digit(2) == 0);
        let place = [(); 3].map(|()| digit(4));
        // One that rests and has its only build on its server as well stays for either.
        let kept = [(); 3].map(|()| digit(3));
        let (rested, only) = (kept.map(|why| why == 1), kept.map(|why| why == 2));
        let active = [true, true, digit(2) == 0];
        (n == 0).then_some(Self { room, active, takes, place, rested, only })
    }

    fn held(&self, server: usize) -> u64 {
        self.place.iter().filter(|p| **p == server).map(|_| 1).sum()
    }

    /// The model's `MayEven(a, s, t)`.
    fn may_even(&self, a: usize, s: usize, t: usize) -> bool {
        let (held_s, held_t, room_s, room_t) = (self.held(s), self.held(t), self.room[s], self.room[t]);
        let apart = 100 * held_s * room_t >= 100 * held_t * room_s + 30 * room_s * room_t;
        let not_too_far = (held_t + 1) * room_s + room_t <= held_s * room_t;
        let evens = self.place[a] == s && self.active[s] && self.active[t] && t != s && self.takes[t];
        evens && held_t < room_t && apart && not_too_far && !self.rested[a] && !self.only[a]
    }

    /// The same state as the code sees it: productions of 512 MB, one that rests as one passed over, and
    /// one with its only build on its server as the application has it.
    fn pool(&self) -> Pool {
        let on = |s: usize| {
            let here = (0..3).filter(|a| self.place[*a] == s);
            let why = |a: usize| {
                let rests = self.rested[a].then_some(PassedOver::Moved);
                rests.or(self.only[a].then_some(PassedOver::Folder))
            };
            let load =
                |a| AppLoad { passed_over: why(a), movable: !self.only[a], ..app(APPS[a], Production) };
            here.map(load).collect()
        };
        let server = |s: usize| PoolServer {
            state: if self.active[s] { PoolState::Active } else { PoolState::Draining },
            labels: ServerLabel::parse_set(if self.takes[s] { "prod" } else { "build" }).unwrap(),
            ..holding(SERVERS[s], self.room[s] * 512, on(s))
        };
        pool((0..3).map(server).collect())
    }
}

/// In every state of three servers and three apps, what is decided is a step the model takes (`DecideEven`), there is a
/// decision wherever the model has one, and the re-check as it is applied is the model's (`Valid`). That no other move is
/// under way is asked by who looks at the pool.
#[test]
fn decides_and_applies_what_the_model_does_in_every_state() {
    for line in RULE {
        assert!(
            SPEC.contains(line),
            "the model's rule changed, and this test holds the code to the old one: {line}"
        );
    }
    let mut decided = 0;
    for state in (0..).map_while(State::nth) {
        let pool = state.pool();
        let mut model = BTreeSet::new();
        for (s, t) in (0..3).flat_map(|s| (0..3).map(move |t| (s, t))) {
            let may: Vec<usize> = (0..3).filter(|a| state.may_even(*a, s, t)).collect();
            model.extend(may.first().map(|a| (s, t, *a)));
            for (a, name) in APPS.iter().enumerate() {
                let decision = even(SERVERS[s], SERVERS[t], name, Production);
                assert_eq!(allowed(&decision, &pool), may.contains(&a), "{decision:?} in {state:?}");
            }
        }
        let code = asked(&pool);
        let known = |(s, t, a): &(usize, usize, usize)| {
            code == Some(even(SERVERS[*s], SERVERS[*t], APPS[*a], Production))
        };
        assert_eq!(code.is_some(), !model.is_empty(), "{state:?}");
        assert!(code.is_none() || model.iter().any(known), "{code:?} in {state:?}");
        decided += usize::from(code.is_some());
    }
    assert!(decided > 1_000, "{decided} states had something to even out");
}

pub(super) fn any_pool() -> impl Strategy<Value = Pool> {
    let memory = prop_oneof![3 => Just(256_u64), 3 => Just(512), 1 => 0..3_000_u64];
    let one = (memory, any::<bool>(), 0..10u8, 0..3u64);
    let apps = prop::collection::vec(one, 0..8);
    let total = prop_oneof![
        3 => prop::sample::select(vec![512_u64, 1024, 2048, 4096]),
        2 => 1..5_000_u64,
        1 => prop::sample::select(vec![0, UNKNOWN_MEMORY_MB]),
    ];
    let labels = prop::sample::subsequence(ServerLabel::KNOWN.to_vec(), 1..=3);
    let kinds = prop::sample::select(vec![None, Some(Arch::X86_64), Some(Arch::Aarch64)]);
    // Its state, what else is set aside on it (a move booked to it), and whether its processors are at work.
    let rest = (0..6u8, prop_oneof![3 => Just(0_u64), 1 => 0..1_000_u64], 0..5u8);
    let server = (apps, total, labels, kinds, rest);
    prop::collection::vec(server, 1..6).prop_map(|servers| {
        let servers = servers.into_iter().enumerate().map(|(i, (apps, total, labels, arch, rest))| {
            let (state, booked, at_work) = rest;
            let apps = apps.into_iter().enumerate().map(|(j, (memory_mb, production, fixed, requests))| {
                let environment = if production { Production } else { Preview };
                AppLoad {
                    memory_mb,
                    movable: fixed > 0,
                    requests: vec![requests; 15],
                    ..app(&format!("prj_{i}_{j}"), environment)
                }
            });
            let mut server = holding(&format!("s{i}"), total, apps.collect());
            server.memory_reserved_mb += booked;
            server.labels = ServerLabel::parse_set(&labels.join(",")).unwrap();
            server.arch = arch;
            if state == 0 {
                server.state = PoolState::Draining;
            }
            if at_work == 0 {
                server.load.cpu_ms = vec![Some(60_000); 15];
            }
            server
        });
        pool(servers.collect())
    })
}

/// Which server each app is on.
fn arrangement(pool: &Pool) -> BTreeMap<ProjectId, ServerId> {
    let on =
        |s: &PoolServer| s.load.apps.iter().map(|a| (a.project.clone(), s.id.clone())).collect::<Vec<_>>();
    pool.servers.iter().flat_map(on).collect()
}

proptest! {
    /// Applied again and again it comes to rest: no arrangement of the apps comes back, and there are only so many. No move
    /// takes a server over its memory, makes its target the fuller one, or takes the last room for a production away.
    #[test]
    fn evening_any_pool_out_comes_to_rest(start in any_pool()) {
        let spare = |p: &Pool| has_spare(&ScalingPolicy::default(), p);
        // The same of the servers that take productions alone, as one can be placed on no other.
        let for_production = |p: &Pool| {
            let servers = p.servers.iter().filter(|s| s.takes(EnvTarget::Production)).cloned().collect();
            spare(&Pool { servers, ..p.clone() })
        };
        let mut now = start;
        let mut seen = BTreeSet::from([arrangement(&now)]);
        while let Some(decision) = asked(&now) {
            prop_assert!(allowed(&decision, &now), "{decision:?} on {now:?}");
            let next = applied(now.clone(), &decision);
            let Scaling::Even { from, to, .. } = &decision else { return Err(TestCaseError::fail("not a move")) };
            let of = |id: &ServerId| next.servers.iter().find(|s| &s.id == id).unwrap();
            let (left, target) = (of(from), of(to));
            prop_assert!(target.memory_reserved_mb <= target.memory_total_mb, "{decision:?} on {now:?}");
            prop_assert!(
                target.memory_reserved_mb * left.memory_total_mb <= left.memory_reserved_mb * target.memory_total_mb,
                "{decision:?} on {now:?}"
            );
            prop_assert!(spare(&next) || !spare(&now), "{decision:?} on {now:?}");
            prop_assert!(for_production(&next) || !for_production(&now), "{decision:?} on {now:?}");
            prop_assert!(seen.insert(arrangement(&next)), "{decision:?} brings an arrangement back: {now:?}");
            now = next;
        }
    }
}
