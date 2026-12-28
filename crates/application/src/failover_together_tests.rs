//! A pass over many teams' servers at once: neither one team's silence nor its trouble is another's.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// Thirty servers of one team that fell silent, each holding an app: asked in turn, each took the probe's whole wait
/// before the next team's failed server was looked at.
#[test]
fn asks_every_quiet_server_together_so_one_teams_silent_ones_hold_up_no_other_team() {
    let mut world = World::new();
    world.team = TeamId::parse("team_quiet").unwrap();
    for n in 0..30 {
        let (id, app) = (format!("srv_quiet{n}"), format!("quiet{n}"));
        world.calls(&id, Some(&format!("203.0.113.{}", 100 + n)));
        world.runs(&app, EnvTarget::Production, &id);
    }
    world.team = TeamId::first();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    *world.routers.together.lock().unwrap() = 31;
    let passed = world.pass();
    assert_eq!(passed.len(), 31);
    let shop = passed.iter().position(|failed| !failed.moved.is_empty());
    assert_eq!(shop.map(|at| passed[at].server.as_str()), Some("srv_a"));
    assert!(shop < Some(2), "each team's first is seen to before any team's second");
}

#[test]
fn a_server_that_cannot_be_seen_through_keeps_no_other_from_its_own() {
    let mut world = World::new();
    for (team, failed, room) in [("team_a", "srv_1", "srv_2"), ("team_b", "srv_3", "srv_4")] {
        world.team = TeamId::parse(team).unwrap();
        world.calls(failed, Some("203.0.113.1"));
        world.runs(&format!("app-{failed}").replace('_', "-"), EnvTarget::Production, failed);
        world.calls(room, Some("198.51.100.2"));
    }
    world.clock.advance(Duration::from_secs(31));
    for (team, room) in [("team_a", "srv_2"), ("team_b", "srv_4")] {
        world.team = TeamId::parse(team).unwrap();
        world.calls(room, Some("198.51.100.2"));
    }
    world.activity.refuse_for(&TeamId::parse("team_a").unwrap());
    let passed = world.pass();
    assert_eq!(passed.len(), 2);
    assert!(passed[0].unfinished.as_deref().is_some_and(|why| why.contains("told to refuse")), "{passed:?}");
    assert!(passed[0].moved.is_empty(), "no app of team_a's moves while its log cannot say so");
    assert_eq!((passed[1].moved.len(), &passed[1].unfinished), (1, &None));
    assert_eq!(world.placed(), ["app-srv-1 production on srv_1", "app-srv-3 production on srv_4"]);
}

/// A router nobody has word from until `seen_to` says another team's failed server has been.
struct SilentUntil<'a>(&'a AtomicBool);

impl UptimeProbe for SilentUntil<'_> {
    async fn check(&self, url: &str) -> Found {
        let mut polls = 0;
        std::future::poll_fn(|_| {
            polls += 1;
            assert!(polls < 1_000, "nothing is done until every router has been asked");
            let silent = url == "http://203.0.113.9/" && !self.0.load(Ordering::SeqCst);
            if silent { Poll::Pending } else { Poll::Ready(()) }
        })
        .await;
        Found::Failed { why: "no answer within 10 s".to_owned(), took_ms: 10_000 }
    }
}

#[test]
fn a_failed_servers_team_is_seen_to_while_another_teams_router_is_still_asked() {
    let mut world = World::new();
    world.team = TeamId::parse("team_quiet").unwrap();
    world.calls("srv_quiet", Some("203.0.113.9"));
    world.runs("quiet", EnvTarget::Production, "srv_quiet");
    world.team = TeamId::first();
    world.calls("srv_a", Some("203.0.113.1"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    let seen_to = AtomicBool::new(false);
    let failing_over = FailingOver {
        servers: &world.servers,
        projects: &world.projects,
        activity: &world.activity,
        domains: &world.domains,
        published: false,
        probe: &SilentUntil(&seen_to),
        clock: &world.clock,
        started: world.started,
        rollouts: &world.rollouts,
    };
    let passed = block_on(failing_over.pass(|failed| {
        // Here the control plane wakes the team's held claims and DNS: the app has moved by then.
        if failed.server == server("srv_a") {
            assert!(world.placed().iter().any(|placed| placed.contains("srv_b")), "{:?}", world.placed());
            seen_to.store(true, Ordering::SeqCst);
        }
        core::future::ready(failed)
    }));
    assert_eq!(passed.unwrap().len(), 2);
}
