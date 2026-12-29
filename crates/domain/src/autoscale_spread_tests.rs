//! A busy production spreads, and its newest spread ends once its servers are quiet (decision 0178).

use std::collections::BTreeSet;

use super::*;
use crate::autoscale::{PoolLimit, decide, still_valid};
use crate::autoscale_load::tests::{cpu, loaded, steady};
use crate::autoscale_words::explain;
use crate::ids::TeamId;

const NOW: Timestamp = Timestamp::from_millis(10_000_000);

fn id(s: &str) -> ServerId {
    ServerId::parse(s).unwrap()
}

fn project(s: &str) -> ProjectId {
    ProjectId::parse(s).unwrap()
}

/// `app` as a production anyone may reach: it may spread.
fn public(mut app: AppLoad) -> AppLoad {
    app.may_spread = true;
    app
}

/// `app` running on its server as a spread.
fn spread_line(app: AppLoad) -> AppLoad {
    AppLoad { spread: true, movable: false, ..public(app) }
}

/// A server whose agent takes spreads.
fn taking(server: PoolServer) -> PoolServer {
    PoolServer { takes_spreads: true, ..server }
}

/// shop alone on s1, whose agent takes spreads, using 85%, 90% and 95% of its two processors.
fn busy_shop() -> PoolServer {
    taking(loaded("s1", 2, &[85, 90, 95], vec![public(steady("shop", cpu(180, 2), 900))]))
}

fn spread_of(app: &str, on: &str, phase: SpreadPhase, made_at: u64) -> Spread {
    Spread {
        team: TeamId::first(),
        project: project(app),
        server: id(on),
        memory_mb: 512,
        phase,
        made_at: Timestamp::from_millis(made_at),
        left_at: None,
    }
}

fn pool(servers: Vec<PoolServer>, spreads: Vec<Spread>) -> Pool {
    Pool {
        servers,
        waiting_mb: 0,
        waited_for: BTreeSet::new(),
        limit: PoolLimit::of(3, 0, 0),
        spreads,
        under_way: vec![],
        wait_for_memory: BTreeSet::new(),
    }
}

fn decide_now(pool: &Pool, last_action: Option<Timestamp>) -> Scaling {
    decide(&ScalingPolicy::default(), pool, last_action, NOW)
}

fn spread(from: &str, to: &str, app: &str) -> Scaling {
    Scaling::Spread { from: id(from), to: id(to), project: project(app) }
}

#[test]
fn a_server_running_one_production_that_may_spread_can_be_busy() {
    assert!(busy(&busy_shop(), &ScalingPolicy::default()).is_some());
    let policy = ScalingPolicy::default();
    let alone = taking(loaded("s1", 2, &[85, 90, 95], vec![steady("shop", cpu(180, 2), 900)]));
    assert_eq!(busy(&alone, &policy), None, "a preview or a private production alone does not");
    let old = PoolServer { takes_spreads: false, ..busy_shop() };
    assert_eq!(busy(&old, &policy), None, "nothing would spread from an agent from before spreads");
    let empty = taking(loaded("s2", 2, &[], vec![]));
    let decided = decide_now(&pool(vec![old, empty], vec![]), None);
    assert_eq!(decided, Scaling::Hold(HoldReason::Steady), "and no server is added for it");
}

#[test]
fn spreads_a_busy_servers_production_to_the_quiet_server_that_takes_spreads_with_the_most_room() {
    let calm = taking(loaded("s2", 2, &[10, 10, 10], vec![steady("docs", cpu(30, 2), 100)]));
    let empty = taking(loaded("s3", 2, &[], vec![]));
    let old = loaded("s4", 2, &[], vec![]);
    let decided = decide_now(&pool(vec![busy_shop(), calm, empty, old], vec![]), None);
    assert_eq!(decided, spread("s1", "s3", "shop"), "s4's agent says nothing of spreads");
}

#[test]
fn never_spreads_where_the_app_already_runs_in_any_phase() {
    let quiet_spread =
        taking(loaded("s2", 2, &[10, 10, 10], vec![spread_line(steady("shop", cpu(30, 2), 900))]));
    let leaving = taking(loaded("s3", 2, &[], vec![]));
    let fresh = taking(PoolServer { memory_reserved_mb: 2048, ..loaded("s4", 2, &[], vec![]) });
    let spreads = vec![
        spread_of("shop", "s2", SpreadPhase::Serving, 1),
        spread_of("shop", "s3", SpreadPhase::Leaving, 2),
    ];
    let decided = decide_now(&pool(vec![busy_shop(), quiet_spread, leaving, fresh], spreads), None);
    assert_eq!(decided, spread("s1", "s4", "shop"));
}

#[test]
fn a_busy_spread_spreads_its_production_further() {
    let home = loaded("s1", 2, &[50, 50, 50], vec![public(steady("shop", cpu(100, 2), 900))]);
    let busy_spread = loaded("s2", 2, &[85, 90, 95], vec![spread_line(steady("shop", cpu(180, 2), 900))]);
    let empty = taking(loaded("s3", 2, &[], vec![]));
    let spreads = vec![spread_of("shop", "s2", SpreadPhase::Serving, 1)];
    let decided = decide_now(&pool(vec![home, taking(busy_spread), empty], spreads), None);
    assert_eq!(decided, spread("s2", "s3", "shop"));
}

#[test]
fn with_no_server_to_spread_to_a_production_moves_where_it_may_or_a_server_is_added() {
    let busy_two = loaded(
        "s1",
        2,
        &[85, 90, 95],
        vec![public(steady("shop", cpu(150, 2), 900)), steady("docs", cpu(120, 2), 300)],
    );
    let old = loaded("s2", 2, &[], vec![]);
    let moved = decide_now(&pool(vec![busy_two, old.clone()], vec![]), None);
    let to_old = Scaling::Relieve {
        from: id("s1"),
        to: id("s2"),
        project: project("shop"),
        environment: EnvTarget::Production,
    };
    assert_eq!(moved, to_old, "an agent from before spreads takes the app whole, as before");
    assert_eq!(
        decide_now(&pool(vec![busy_shop(), old], vec![]), None),
        Scaling::ScaleOut,
        "its only app moves not"
    );
}

#[test]
fn a_spread_waits_out_the_cooldown() {
    let empty = taking(loaded("s2", 2, &[], vec![]));
    let just_now = Some(Timestamp::from_millis(NOW.as_millis() - 60_000));
    let decided = decide_now(&pool(vec![busy_shop(), empty], vec![]), just_now);
    assert_eq!(decided, Scaling::Hold(HoldReason::CoolingDown));
}

/// shop at home on s1 and spread to s2 and s3, every server quiet.
fn quiet_shop(made: [u64; 2]) -> Pool {
    let line = || steady("shop", cpu(20, 2), 300);
    let home = loaded("s1", 2, &[10, 10, 10], vec![public(line())]);
    let b = taking(loaded("s2", 2, &[10, 10, 10], vec![spread_line(line())]));
    let c = taking(loaded("s3", 2, &[10, 10, 10], vec![spread_line(line())]));
    let spreads = vec![
        spread_of("shop", "s2", SpreadPhase::Serving, made[0]),
        spread_of("shop", "s3", SpreadPhase::Starting, made[1]),
    ];
    pool(vec![home, b, c], spreads)
}

#[test]
fn ends_the_newest_spread_once_every_server_of_its_production_is_quiet() {
    let end = |server: &str| Scaling::EndSpread { project: project("shop"), server: id(server) };
    assert_eq!(decide_now(&quiet_shop([1, 2]), None), end("s3"));
    assert_eq!(decide_now(&quiet_shop([2, 1]), None), end("s2"));
}

#[test]
fn keeps_a_spread_while_any_of_its_servers_is_not_quiet_or_its_requests_climb() {
    let mut warm = quiet_shop([1, 2]);
    warm.servers[1] =
        taking(loaded("s2", 2, &[40, 40, 40], vec![spread_line(steady("shop", cpu(80, 2), 300))]));
    assert_ne!(decide_now(&warm, None), Scaling::EndSpread { project: project("shop"), server: id("s3") });
    let mut climbing = quiet_shop([1, 2]);
    for server in &mut climbing.servers {
        for app in &mut server.load.apps {
            app.requests = (1..=15).map(|m| m * 40).collect();
        }
    }
    assert!(!matches!(decide_now(&climbing, None), Scaling::EndSpread { .. }), "its requests climb");
}

#[test]
fn a_leaving_spread_is_not_ended_again() {
    let mut leaving = quiet_shop([1, 2]);
    for spread in &mut leaving.spreads {
        spread.phase = SpreadPhase::Leaving;
    }
    assert!(!matches!(decide_now(&leaving, None), Scaling::EndSpread { .. }));
}

#[test]
fn a_spread_or_its_end_holds_only_while_the_pool_still_allows_it() {
    let empty = taking(loaded("s2", 2, &[], vec![]));
    let now = pool(vec![busy_shop(), empty.clone()], vec![]);
    assert!(still_valid(&spread("s1", "s2", "shop"), &ScalingPolicy::default(), &now));
    let taken =
        pool(vec![busy_shop(), empty.clone()], vec![spread_of("shop", "s2", SpreadPhase::Starting, 1)]);
    assert!(
        !still_valid(&spread("s1", "s2", "shop"), &ScalingPolicy::default(), &taken),
        "another control plane spread it there first"
    );
    let full = pool(vec![busy_shop(), PoolServer { memory_reserved_mb: 4000, ..empty }], vec![]);
    assert!(!still_valid(&spread("s1", "s2", "shop"), &ScalingPolicy::default(), &full));
    let end = Scaling::EndSpread { project: project("shop"), server: id("s3") };
    assert!(still_valid(&end, &ScalingPolicy::default(), &quiet_shop([1, 2])));
    let mut left = quiet_shop([1, 2]);
    left.spreads.retain(|s| s.server != id("s3"));
    assert!(!still_valid(&end, &ScalingPolicy::default(), &left));
}

#[test]
fn says_why_it_spread_and_why_a_spread_ended() {
    let empty = taking(loaded("s2", 2, &[], vec![]));
    let busy_pool = pool(vec![busy_shop(), empty], vec![]);
    assert_eq!(
        explain(&spread("s1", "s2", "shop"), &ScalingPolicy::default(), &busy_pool),
        "s1's apps used 85%, 90% and 95% of its 2 processors in the last 3 minutes, above 80%; s2 is quiet and has \
         room for it"
    );
    let end = Scaling::EndSpread { project: project("shop"), server: id("s3") };
    assert_eq!(
        explain(&end, &ScalingPolicy::default(), &quiet_shop([1, 2])),
        "shop's production's servers (s1, s2 and s3) used no more than 30% of their processors in each of the last 3 \
         minutes, and its requests are not rising"
    );
}

#[test]
fn a_team_with_no_cloud_spreads_and_ends_spreads_and_does_nothing_else() {
    let empty = taking(loaded("s2", 2, &[], vec![]));
    let policy = ScalingPolicy::default();
    assert_eq!(
        spreading(&policy, &pool(vec![busy_shop(), empty], vec![]), None, NOW),
        spread("s1", "s2", "shop")
    );
    let end = Scaling::EndSpread { project: project("shop"), server: id("s3") };
    assert_eq!(spreading(&policy, &quiet_shop([1, 2]), None, NOW), end);
    let busy_two = loaded(
        "s1",
        2,
        &[85, 90, 95],
        vec![steady("shop", cpu(150, 2), 900), steady("docs", cpu(120, 2), 300)],
    );
    let room = loaded("s2", 2, &[], vec![]);
    assert_eq!(
        spreading(&policy, &pool(vec![busy_two], vec![]), None, NOW),
        Scaling::Hold(HoldReason::Steady)
    );
    assert_eq!(
        spreading(&policy, &pool(vec![busy_shop(), room], vec![]), None, NOW),
        Scaling::Hold(HoldReason::Steady)
    );
}
