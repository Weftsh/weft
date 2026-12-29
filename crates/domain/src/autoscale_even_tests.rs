//! One app moves from a full server to an emptier one, until no two are far apart (decision 0246).

use std::collections::BTreeSet;

use super::*;
use crate::autoscale::{PoolLimit, still_valid};
use crate::autoscale_load::tests::{cpu, loaded, steady};
use crate::autoscale_words::explain;
use crate::connect::Arch;
use crate::ids::TeamId;
use crate::placement::ServerLabel;
use crate::spreads::{Spread, SpreadPhase};
use crate::time::Timestamp;
use EnvTarget::{Preview, Production};

pub(crate) fn id(s: &str) -> ServerId {
    ServerId::parse(s).unwrap()
}

pub(crate) fn project(s: &str) -> ProjectId {
    ProjectId::parse(s).unwrap()
}

/// A production of 512 MB, or a project's previews of 256 MB.
pub(crate) fn app(name: &str, environment: EnvTarget) -> AppLoad {
    let memory_mb = if environment == Production { 512 } else { 256 };
    AppLoad { environment, memory_mb, ..steady(name, 0, 100) }
}

fn productions(names: &[&str]) -> Vec<AppLoad> {
    names.iter().map(|name| app(name, Production)).collect()
}

/// An active server of `total` MB whose processors are idle, with what `apps` set aside: any figure, so its agent takes
/// them.
pub(crate) fn holding(name: &str, total: u64, apps: Vec<AppLoad>) -> PoolServer {
    let reserved = apps.iter().map(|a| a.memory_mb).sum();
    PoolServer {
        memory_total_mb: total,
        memory_reserved_mb: reserved,
        takes_memory: true,
        ..loaded(name, 2, &[0, 0, 0], apps)
    }
}

pub(crate) fn pool(servers: Vec<PoolServer>) -> Pool {
    Pool {
        servers,
        waiting_mb: 0,
        waited_for: BTreeSet::new(),
        limit: PoolLimit::of(3, 0, 0),
        spreads: vec![],
        under_way: vec![],
        wait_for_memory: BTreeSet::new(),
    }
}

pub(super) fn asked(pool: &Pool) -> Option<Scaling> {
    evening_out(&ScalingPolicy::default(), pool)
}

pub(super) fn allowed(decision: &Scaling, pool: &Pool) -> bool {
    still_valid(decision, &ScalingPolicy::default(), pool)
}

pub(super) fn even(from: &str, to: &str, app: &str, environment: EnvTarget) -> Scaling {
    Scaling::Even { from: id(from), to: id(to), project: project(app), environment }
}

/// The pool once `decision`'s app has moved.
pub(super) fn applied(mut pool: Pool, decision: &Scaling) -> Pool {
    let Scaling::Even { from, to, project, environment } = decision else { panic!("{decision:?}") };
    let home = pool.servers.iter_mut().find(|s| &s.id == from).unwrap();
    let at = home.load.apps.iter().position(|a| &a.project == project && a.environment == *environment);
    let app = home.load.apps.remove(at.unwrap());
    home.memory_reserved_mb -= app.memory_mb;
    home.apps -= 1;
    let target = pool.servers.iter_mut().find(|s| &s.id == to).unwrap();
    target.memory_reserved_mb += app.memory_mb;
    target.apps += 1;
    target.load.apps.push(app);
    pool
}

/// Applies the answer until there is none: what moved, and the pool then.
fn settled(mut pool: Pool) -> (Vec<Scaling>, Pool) {
    let mut moves = Vec::new();
    while let Some(decision) = asked(&pool) {
        pool = applied(pool, &decision);
        moves.push(decision);
        assert!(moves.len() < 100, "it goes on for ever: {moves:?}");
    }
    (moves, pool)
}

fn reserved(pool: &Pool) -> Vec<u64> {
    pool.servers.iter().map(|s| s.memory_reserved_mb).collect()
}

const EIGHT: [&str; 8] = ["a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8"];
const EIGHT_MORE: [&str; 8] = ["b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8"];

#[test]
fn evens_two_full_servers_and_an_almost_empty_one_out_until_no_two_are_far_apart() {
    let (moves, after) = settled(pool(vec![
        holding("s1", 4096, productions(&EIGHT)),
        holding("s2", 4096, productions(&EIGHT_MORE)),
        holding("s3", 4096, productions(&["c1"])),
    ]));
    assert_eq!(moves.first(), Some(&even("s1", "s3", "a1", Production)));
    // Two apps apart is 25 points, three would be 37.
    assert_eq!(reserved(&after), [3072, 3072, 2560], "{moves:?}");
}

#[test]
fn moves_one_app_of_two_on_a_small_server_to_the_empty_one() {
    let (moves, after) =
        settled(pool(vec![holding("s1", 1024, productions(&["a1", "a2"])), holding("s2", 1024, vec![])]));
    assert_eq!(moves, [even("s1", "s2", "a1", Production)]);
    assert_eq!(reserved(&after), [512, 512]);
}

/// `AutoscalerMC.must-fail-even.cfg`: were an app to move whenever the other server is emptier, this one would go to s2 and
/// back, for ever.
#[test]
fn leaves_an_app_that_would_only_change_places() {
    let one = pool(vec![holding("s1", 1024, productions(&["a1"])), holding("s2", 1024, vec![])]);
    assert_eq!(asked(&one), None);
    assert!(!allowed(&even("s1", "s2", "a1", Production), &one));
}

#[test]
fn never_makes_a_small_server_the_fuller_one() {
    let six = productions(EIGHT.get(..6).unwrap());
    let (moves, after) = settled(pool(vec![holding("s1", 4096, six), holding("s2", 1024, vec![])]));
    assert_eq!(moves, [even("s1", "s2", "a1", Production)]);
    assert_eq!(reserved(&after), [2560, 512]);
    // 50 points apart, and after a move the small server would have 50% and the other 37%.
    let four = productions(EIGHT.get(..4).unwrap());
    assert_eq!(asked(&pool(vec![holding("s1", 4096, four), holding("s2", 1024, vec![])])), None);
}

#[test]
fn moves_only_previews_to_a_server_labelled_for_previews() {
    // Four productions and the previews of eight projects.
    let full = |name: &str| {
        let production = (0..4).map(|i| app(&format!("{name}_{i}"), Production));
        holding(name, 4096, production.chain((4..12).map(|i| app(&format!("{name}_{i}"), Preview))).collect())
    };
    let only =
        PoolServer { labels: ServerLabel::parse_set("preview").unwrap(), ..holding("s3", 4096, vec![]) };
    let (moves, after) = settled(pool(vec![full("s1"), full("s2"), only]));
    assert_eq!(moves.len(), 8);
    for moved in &moves {
        assert!(
            matches!(moved, Scaling::Even { to, environment: Preview, .. } if to == &id("s3")),
            "{moved:?}"
        );
    }
    assert_eq!(reserved(&after), [3072, 3072, 2048], "25 points apart");
}

#[test]
fn acts_from_thirty_points_apart_and_not_below() {
    let at = |reserved: u64| {
        let full = holding("s1", 1000, vec![AppLoad { memory_mb: 100, ..app("a1", Production) }]);
        pool(vec![PoolServer { memory_reserved_mb: reserved, ..full }, holding("s2", 1000, vec![])])
    };
    assert_eq!(asked(&at(300)), Some(even("s1", "s2", "a1", Production)));
    assert_eq!(asked(&at(299)), None);
    let further = ScalingPolicy { apart_points: 31, ..ScalingPolicy::default() };
    assert_eq!(evening_out(&further, &at(300)), None, "the number is the policy's");
}

/// Two productions on a full s1 of 1024 MB, and s2 as `change` makes it of an empty one.
fn onto(change: impl Fn(PoolServer) -> PoolServer) -> Pool {
    let full = PoolServer { arch: Some(Arch::X86_64), ..holding("s1", 1024, productions(&["a1", "a2"])) };
    pool(vec![full, change(holding("s2", 1024, vec![]))])
}

#[test]
fn moves_only_to_an_active_quiet_server_that_takes_the_app_and_can_run_it() {
    let move_a1 = even("s1", "s2", "a1", Production);
    let goes = |pool: &Pool| {
        let answer = asked(pool);
        assert_eq!(answer.is_some(), allowed(&move_a1, pool), "asked again as it is applied: {pool:?}");
        answer.is_some()
    };
    assert!(goes(&onto(|s| s)));
    assert!(goes(&onto(|s| PoolServer { arch: Some(Arch::X86_64), ..s })));
    assert!(!goes(&onto(|s| PoolServer { arch: Some(Arch::Aarch64), ..s })), "another kind of processor");
    let labels = ServerLabel::parse_set("preview,build").unwrap();
    assert!(!goes(&onto(|s| PoolServer { labels: labels.clone(), ..s })), "it takes no productions");
    for state in [PoolState::Draining, PoolState::Provisioning] {
        assert!(!goes(&onto(|s| PoolServer { state, ..s })), "{state:?}");
    }
    let running = |percent: u64| {
        let docs = vec![AppLoad { memory_mb: 0, ..app("docs", Preview) }];
        let idle = holding("s2", 1024, docs);
        onto(|_| PoolServer {
            load: loaded("s2", 2, &[percent; 3], idle.load.apps.clone()).load,
            ..idle.clone()
        })
    };
    assert!(goes(&running(30)));
    assert!(!goes(&running(31)), "its processors are at work");
    // Set aside past its memory, s1 would be the fuller one still.
    let mut no_room = onto(|s| PoolServer { memory_total_mb: 511, ..s });
    no_room.servers[0].memory_reserved_mb = 4096;
    assert!(!goes(&no_room));
}

#[test]
fn never_moves_a_production_onto_a_server_that_runs_a_spread_of_it() {
    let spread = |phase| Spread {
        team: TeamId::first(),
        project: project("a1"),
        server: id("s2"),
        memory_mb: 512,
        phase,
        made_at: Timestamp::from_millis(1),
        left_at: None,
    };
    let with = |phase| Pool { spreads: vec![spread(phase)], ..onto(|s| s) };
    for phase in [SpreadPhase::Starting, SpreadPhase::Serving, SpreadPhase::Leaving] {
        assert_eq!(asked(&with(phase)), Some(even("s1", "s2", "a2", Production)), "{phase:?}");
        assert!(!allowed(&even("s1", "s2", "a1", Production), &with(phase)));
    }
    let mut previews = with(SpreadPhase::Serving);
    previews.servers[0].load.apps[0].environment = Preview;
    assert_eq!(
        asked(&previews),
        Some(even("s1", "s2", "a1", Preview)),
        "its project's previews are another app"
    );
}

#[test]
fn a_server_that_cannot_tell_its_memory_is_neither_the_fullest_nor_the_emptiest() {
    let untold = |s| PoolServer { memory_total_mb: UNKNOWN_MEMORY_MB, ..s };
    assert_eq!(asked(&onto(untold)), None);
    assert_eq!(asked(&onto(|s| PoolServer { memory_total_mb: 0, ..s })), None);
    let mut zero = onto(|s| s);
    zero.servers[0].memory_total_mb = 0;
    assert_eq!(asked(&zero), None, "nor is one that says it has none");
    let mut three = onto(untold);
    three.servers.push(holding("s3", 1024, vec![]));
    assert_eq!(asked(&three), Some(even("s1", "s3", "a1", Production)), "it keeps no others from it");
}

#[test]
fn keeps_the_last_room_for_one_more_production_app() {
    let small = |others: Vec<PoolServer>| {
        let mut servers = vec![
            holding("s1", 1024, vec![app("a1", Production), app("a2", Preview), app("a3", Preview)]),
            holding("s2", 512, vec![]),
        ];
        servers.extend(others);
        pool(servers)
    };
    // s2 would have 256 MB left, and s1 as much.
    let last = small(vec![]);
    assert_eq!(asked(&last), None);
    assert!(!allowed(&even("s1", "s2", "a2", Preview), &last));
    let spare = small(vec![holding("s3", 2048, productions(&["b1", "b2", "b3"]))]);
    assert_eq!(asked(&spare), Some(even("s1", "s2", "a2", Preview)), "s3 has it still");
    let mut none = last;
    none.servers[1].memory_total_mb = 511;
    assert_eq!(asked(&none), Some(even("s1", "s2", "a2", Preview)), "there was no such room to keep");
}

#[test]
fn keeps_the_last_room_on_a_server_that_takes_productions() {
    let previews = |names: &[&str]| names.iter().map(|name| app(name, Preview)).collect::<Vec<_>>();
    // `full` takes only previews: the room a move leaves on it is of no use to a production.
    let onto_the_last = |full: PoolServer, others: Vec<PoolServer>| {
        let mut servers = vec![
            PoolServer { labels: ServerLabel::parse_set("preview").unwrap(), ..full },
            PoolServer {
                labels: ServerLabel::parse_set("prod,preview").unwrap(),
                ..holding("s2", 1024, productions(&["a1"]))
            },
        ];
        servers.extend(others);
        pool(servers)
    };
    let fifteen = [&EIGHT[..], &EIGHT_MORE[..7]].concat();
    let full = holding("s1", 4096, previews(&fifteen));
    let last = onto_the_last(full.clone(), vec![]);
    assert_eq!(asked(&last), None, "s1 would have 512 MB free, and s2 only 256");
    assert!(!allowed(&even("s1", "s2", "a1", Preview), &last));
    let roomy =
        holding("s1", 8192, vec![AppLoad { memory_mb: 7424, ..app("a1", Preview) }, app("a2", Preview)]);
    assert_eq!(asked(&onto_the_last(roomy, vec![])), None, "s1 had the room before, too");
    let elsewhere = holding("s3", 2048, productions(&["b1", "b2", "b3"]));
    let spare = onto_the_last(full.clone(), vec![elsewhere]);
    assert_eq!(asked(&spare), Some(even("s1", "s2", "a1", Preview)), "s3 has it still");
    let mut none = onto_the_last(full, vec![]);
    none.servers[1].memory_total_mb = 1023;
    assert_eq!(asked(&none), Some(even("s1", "s2", "a1", Preview)), "there was no such room to keep");
}

#[test]
fn takes_the_app_asked_least_then_the_largest_then_the_lowest_id() {
    let busy_as =
        |name: &str, requests: u64, memory_mb: u64| AppLoad { memory_mb, ..steady(name, 0, requests) };
    let first_of =
        |apps: Vec<AppLoad>| match asked(&pool(vec![holding("s1", 1024, apps), holding("s2", 4096, vec![])]))
        {
            Some(Scaling::Even { project, .. }) => project.to_string(),
            other => format!("{other:?}"),
        };
    assert_eq!(first_of(vec![busy_as("a1", 9, 512), busy_as("a2", 8, 256)]), "a2");
    assert_eq!(first_of(vec![busy_as("a1", 9, 256), busy_as("a2", 9, 512)]), "a2");
    assert_eq!(first_of(vec![busy_as("a2", 9, 512), busy_as("a1", 9, 512)]), "a1");
    let once = AppLoad { requests: [vec![0; 14], vec![100]].concat(), ..busy_as("a1", 0, 512) };
    assert_eq!(first_of(vec![once, busy_as("a2", 7, 512)]), "a1", "over all the minutes, not each");
    let pinned = AppLoad { movable: false, ..busy_as("a1", 0, 512) };
    assert_eq!(first_of(vec![pinned, busy_as("a2", 9, 512)]), "a2", "one that may not move is passed over");
    assert_eq!(
        first_of(vec![busy_as("a1", 0, 0), busy_as("a2", 8, 512), busy_as("a3", 9, 512)]),
        "a2",
        "as is one with no memory"
    );
    let spread = AppLoad { spread: true, ..busy_as("a1", 0, 512) };
    assert_eq!(first_of(vec![spread, busy_as("a2", 9, 512)]), "a2", "and so is a spread");
}

#[test]
fn tries_the_next_two_servers_when_nothing_on_the_fullest_can_go_to_the_emptiest() {
    let mut fixed = productions(&EIGHT);
    for app in &mut fixed {
        app.movable = false;
    }
    let less = productions(EIGHT_MORE.get(..7).unwrap());
    let elsewhere = pool(vec![
        holding("s1", 4096, fixed),
        holding("s2", 4096, less.clone()),
        holding("s3", 4096, vec![]),
    ]);
    assert_eq!(asked(&elsewhere), Some(even("s2", "s3", "b1", Production)), "the next fullest");
    let previews_only =
        PoolServer { labels: ServerLabel::parse_set("preview").unwrap(), ..holding("s3", 4096, vec![]) };
    let onto_next = pool(vec![
        holding("s1", 4096, productions(&EIGHT)),
        holding("s2", 4096, less),
        previews_only,
        holding("s4", 4096, productions(&["c1"])),
    ]);
    assert_eq!(
        asked(&onto_next),
        Some(even("s1", "s4", "a1", Production)),
        "the next emptiest, the fullest first"
    );
}

#[test]
fn a_decision_holds_only_while_the_pool_still_allows_it() {
    let before = onto(|s| s);
    let first = asked(&before).unwrap();
    assert!(allowed(&first, &before));
    // `AutoscalerMC.must-fail-even-unchecked.cfg`: two control planes decided on the same pool, each its own app.
    let second = even("s1", "s2", "a2", Production);
    assert!(allowed(&second, &before));
    let after = applied(before.clone(), &first);
    assert!(!allowed(&second, &after), "the emptiest server would become the fullest");
    assert!(!allowed(&first, &after), "the app is there already");
    let mut fixed = before.clone();
    fixed.servers[0].load.apps[0].movable = false;
    assert!(!allowed(&first, &fixed), "a custom domain reaches it there now");
    fixed.servers[0].load.apps[1] = app("a1", Preview);
    assert!(!allowed(&first, &fixed), "its previews may move, but they are another app");
    assert!(!allowed(&even("s1", "s1", "a1", Production), &before));
    assert!(!allowed(&even("s1", "s9", "a1", Production), &before), "a server that is gone");
}

#[test]
fn says_both_servers_and_their_shares() {
    let three = pool(vec![
        holding("srv_1", 4096, productions(&EIGHT)),
        holding("srv_2", 4096, productions(&EIGHT_MORE)),
        holding("srv_3", 4096, productions(&["c1"])),
    ]);
    assert_eq!(
        explain(&asked(&three).unwrap(), &ScalingPolicy::default(), &three),
        "srv_1 has 100% of its memory set aside and srv_3 12%: moving an app evens them out"
    );
}

#[test]
fn a_server_at_work_may_be_the_one_an_app_leaves() {
    let mut warm = onto(|s| s);
    warm.servers[0].load.cpu_ms = vec![Some(cpu(50, 2)); 15];
    assert_eq!(asked(&warm), Some(even("s1", "s2", "a1", Production)));
}
