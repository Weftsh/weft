//! A rebuild for a server a production spreads to (decision 0178): a spread runs the production's web processes
//! there, so that server may build the production's revision from its commit, as a team with no bucket hands it no
//! build otherwise.

use weft_domain::{AgentReport, EnvTarget, Spread, SpreadEvent, SpreadPhase, TeamId, Timestamp};
use weft_ports::{ServerStore, SpreadStore};
use weft_testkit::block_on;

use super::{World, live_on_s1, project, server, shop};

fn called_in(world: &World, id: &str) {
    let report = AgentReport::new("0.1.0", Some(4096));
    block_on(world.servers.seen(&server(id), &TeamId::first(), &report, Timestamp::from_millis(1_000)))
        .unwrap();
}

fn spread_to(world: &World, id: &str) -> bool {
    let spread = Spread {
        team: TeamId::first(),
        project: project().id,
        server: server(id),
        memory_mb: 512,
        phase: SpreadPhase::Starting,
        made_at: Timestamp::from_millis(1_000),
        left_at: None,
    };
    block_on(world.servers.spread(spread, Timestamp::from_millis(0))).unwrap()
}

#[test]
fn builds_a_production_again_for_a_server_it_spreads_to_while_the_spread_runs_there() {
    let world = World::new();
    called_in(&world, "s1");
    called_in(&world, "s2");
    called_in(&world, "s3");
    let revision = live_on_s1(&world, &"c".repeat(40));
    let rebuild = |on: &str, folder: &str| {
        block_on(world.builds().rebuild(&[project()], &project(), &revision, &server(on), folder, false))
            .unwrap()
    };
    assert_eq!(rebuild("s2", "f1"), None, "nothing spreads shop to s2 yet");
    assert!(spread_to(&world, "s2"));
    let job = rebuild("s2", "f1").expect("spread: s2 may build shop's production");
    assert_eq!(job.kind.only_for(), Some(&server("s2")), "for s2 alone");
    assert_eq!(rebuild("s3", "f1"), None, "shop spreads to s2, not s3");
    let (project, s2) = (project().id, server("s2"));
    assert!(block_on(world.servers.advance_spread(&project, &s2, SpreadEvent::Serve)).unwrap());
    assert!(block_on(world.servers.advance_spread(&project, &s2, SpreadEvent::End)).unwrap());
    assert!(rebuild("s2", "f2").is_some(), "leaving, it still serves what reaches it");
    assert!(block_on(world.servers.names_left(&project, &s2, Timestamp::from_millis(2_000))).unwrap());
    assert!(block_on(world.servers.advance_spread(&project, &s2, SpreadEvent::Gone)).unwrap());
    assert_eq!(rebuild("s2", "f3"), None, "gone: shop runs on s1 alone");
}

#[test]
fn builds_no_preview_for_a_server_its_production_spreads_to() {
    let world = World::new();
    called_in(&world, "s1");
    called_in(&world, "s2");
    live_on_s1(&world, &"c".repeat(40));
    assert!(spread_to(&world, "s2"));
    let (preview, _) = block_on(world.builds().deploy(&project(), "feature", None)).unwrap();
    assert_eq!(preview.environment, EnvTarget::Preview);
    let job = block_on(world.builds().claim(&server("s1"), &TeamId::first(), &shop())).unwrap().unwrap();
    block_on(world.builds().report(
        &job.id,
        &server("s1"),
        weft_domain::BuildEnd::Ready,
        Vec::new(),
        Some("d".repeat(40)),
        None,
    ))
    .unwrap();
    let rebuilt =
        block_on(world.builds().rebuild(&[project()], &project(), &preview.id, &server("s2"), "f1", false))
            .unwrap();
    assert_eq!(rebuilt, None, "a preview never spreads: s2 runs shop's production alone");
}
