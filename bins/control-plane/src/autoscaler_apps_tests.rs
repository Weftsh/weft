//! Where apps are, as a pass over two teams reads it once for both (decision 1240).

use weft_domain::{JobKind, MemoryFigure, Move};
use weft_ports::JobQueue;
use weft_testkit::gone_projects::{booking, spreading};
use weft_testkit::job_queue::build_job;

use super::*;

impl World {
    /// `team`'s own server is all but full of two apps of `memory_mb`: one booked to move to a second server, one that
    /// spreads to a third, neither with room for more.
    async fn full(&self, team: &TeamId, memory_mb: u64) {
        let (servers, now) = (&self.state.servers, self.clock.now());
        let [own, to, third] =
            ["own", "to", "spread"].map(|name| ServerId::parse(&format!("srv_{name}_{team}")).unwrap());
        for server in [&to, &third] {
            let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(2_100)) };
            assert!(servers.seen(server, team, &report, now).await.unwrap());
        }
        let mover = self.runs(team, "mover", memory_mb).await;
        let spreads = self.runs(team, "spreads", memory_mb).await;
        let spread = Spread { team: team.clone(), server: third, ..spreading(&spreads) };
        assert!(servers.spread(spread, Timestamp::from_millis(0)).await.unwrap());
        let moving = Move { team: team.clone(), from: own, to, memory_mb, ..booking(&mover) };
        assert!(servers.book(moving).await.unwrap());
    }
}

/// With the other's apps, spreads or moves among its own, a team's reason would name another number.
#[tokio::test]
async fn a_pass_decides_for_each_team_what_a_look_at_it_alone_does() {
    let (together, apart) = (World::new().await, World::new().await);
    for world in [&together, &apart] {
        for (team, memory_mb) in world.teams.iter().zip([2_000, 1_900]) {
            world.full(team, memory_mb).await;
        }
    }
    let looks = autoscale_every_team(&together.state).await;
    let of_full = [
        "8000 of 8296 MB is set aside on active servers (96%)",
        "7600 of 8296 MB is set aside on active servers (91%)",
    ];
    for ((team, look), of_full) in looks.into_iter().zip(of_full) {
        let alone = autoscale_once(&apart.state, &team, true).await.unwrap();
        let look = look.unwrap();
        assert_eq!((look.failed.len(), alone.failed.len()), (0, 0), "{look:?} {alone:?}");
        let [entry] = look.wrote.as_slice() else { panic!("{team}: {look:?}") };
        assert!(entry.done && entry.what.starts_with("added srv_"), "{entry:?}");
        assert_eq!(entry.why, format!("{of_full}, above 80%"), "{team}");
        assert_eq!(alone.wrote.iter().map(|entry| &entry.why).collect::<Vec<_>>(), [&entry.why], "{team}");
    }
}

#[tokio::test]
async fn a_read_of_where_apps_are_that_fails_skips_the_pass_and_says_so_once() {
    let world = World::new().await;
    let retired = [world.retired(&world.teams[0]).await, world.retired(&world.teams[1]).await];
    world.state.projects.fail(true);
    let said = world.errors_of_a_pass().await;
    assert!(said.len() == 1 && said[0].1.ends_with("the fake projects were told to fail"), "{said:?}");
    for team in &world.teams {
        assert_eq!(world.log(team).await, [""; 0], "no team was looked at");
    }
    world.state.projects.fail(false);
    assert_eq!(world.errors_of_a_pass().await, []);
    for (team, server) in world.teams.iter().zip(retired) {
        assert_eq!(world.log(team).await, [format!("destroyed {server} in hetzner")]);
    }
}

/// The spreads are the first that a pass reads, before it knows which teams to look at. The five seconds go by right
/// after that, and all the rest is new.
#[tokio::test]
async fn what_a_pass_read_is_as_old_as_its_spreads() {
    for (passed, read_again) in [(Duration::from_millis(4_999), 0), (weft_application::OLD_AFTER, 2)] {
        let world = World::new().await;
        let clock = Arc::clone(&world.clock);
        world.state.servers.after_the_next_read(move |_| clock.advance(passed));
        let reads = world.state.clouds.looks();
        assert_eq!(world.errors_of_a_pass().await, []);
        // The fakes read for a list of teams by reading for each.
        assert_eq!(world.state.clouds.looks() - reads, 2 + read_again, "{passed:?}");
    }
}

/// Rows read again for one team were handed to its look with every team's apps in them: a server was then made, and
/// billed, in `team_a`'s account for the build that waits in `team_b`.
#[tokio::test]
async fn a_build_that_waits_gets_a_server_in_its_own_teams_account_however_old_the_rows_are() {
    for passed in [Duration::from_millis(4_999), weft_application::OLD_AFTER] {
        let world = World::new().await;
        let [_, b] = &world.teams;
        for team in &world.teams {
            let own = ServerId::parse(&format!("srv_own_{team}")).unwrap();
            let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(1_024)) };
            assert!(world.state.servers.seen(&own, team, &report, world.clock.now()).await.unwrap());
        }
        let mut waits = project("prj_waits", b.as_str(), "waits");
        waits.memory.production = MemoryFigure::parse("2048").unwrap();
        let mut job = build_job("job_waits", "rev_waits", 1);
        let JobKind::Build { project, .. } = &mut job.kind else { panic!("{job:?}") };
        project.clone_from(&waits.id);
        world.state.projects.create(waits).await.unwrap();
        world.state.jobs.enqueue(job).await.unwrap();
        let clock = Arc::clone(&world.clock);
        world.state.servers.after_the_next_read(move |_| clock.advance(passed));
        assert_eq!(world.errors_of_a_pass().await, []);
        assert_eq!((world.machines(0).await.len(), world.machines(1).await.len()), (0, 1), "{passed:?}");
    }
}

/// Nine builds of 512 MB are more than a server of 4096 MB takes. Counted for `team_a` as well, they would have it add
/// one (`specs/tla/Placement.tla`).
#[tokio::test]
async fn as_many_builds_of_one_team_as_no_server_takes_add_none_to_the_others_pool() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    for i in 0..9 {
        let waits = project(&format!("prj_waits_{i}"), b.as_str(), &format!("waits-{i}"));
        let mut job = build_job(&format!("job_{i}"), &format!("rev_{i}"), 1);
        let JobKind::Build { project, .. } = &mut job.kind else { panic!("{job:?}") };
        project.clone_from(&waits.id);
        world.state.projects.create(waits).await.unwrap();
        world.state.jobs.enqueue(job).await.unwrap();
    }
    assert_eq!(world.errors_of_a_pass().await, []);
    assert_eq!((world.log(a).await, world.log(b).await.len()), (vec![], 1));
    assert_eq!((world.machines(0).await.len(), world.machines(1).await.len()), (0, 1));
}

/// Read as "none", its edge would leave a server that visitors reach free to remove.
#[tokio::test]
async fn a_team_whose_edge_does_not_read_back_has_no_look_at_its_pool_and_the_other_has_its_own() {
    let world = World::new().await;
    let [a, b] = &world.teams;
    let (kept, idle) = (world.made(a).await, world.made(b).await);
    world.state.servers.fail_edge_of(a);
    let unread = "the server registry is unavailable: the edge does not read back";
    assert_eq!(world.errors_of_a_pass().await, [(a.to_string(), unread.to_owned())]);
    assert_eq!((world.log(a).await, world.machines(0).await), (vec![], vec![machine_name(&kept)]));
    let records = world.state.servers.list(a).await.unwrap();
    assert!(records.iter().all(|record| record.standing == Standing::Active), "{records:?}");
    assert_eq!(world.log(b).await, [format!("draining {idle}, which runs no apps, to remove it")]);
}

#[tokio::test]
async fn a_read_of_every_teams_domains_or_edges_that_fails_skips_the_pass_and_says_so_once() {
    let world = World::new().await;
    let retired = [world.retired(&world.teams[0]).await, world.retired(&world.teams[1]).await];
    for (domains, unread) in [(true, "the fake domains were told to fail"), (false, "it does not answer")] {
        let fails = |failing| match domains {
            true => world.state.custom_domains.fail(failing),
            false => world.state.servers.fail_edges(failing),
        };
        fails(true);
        let said = world.errors_of_a_pass().await;
        assert!(said.len() == 1 && said[0].1.ends_with(unread), "{said:?}");
        for team in &world.teams {
            assert_eq!(world.log(team).await, [""; 0], "no team was looked at");
        }
        fails(false);
    }
    assert_eq!(world.errors_of_a_pass().await, []);
    for (team, server) in world.teams.iter().zip(retired) {
        assert_eq!(world.log(team).await, [format!("destroyed {server} in hetzner")]);
    }
}

/// Both teams have the same apps on the same servers, and only one's did anything. With the other's minutes among its
/// own, the idle team's servers would read as busy, and with none the busy one's as idle.
#[tokio::test]
async fn what_one_teams_apps_did_is_never_on_the_others_servers() {
    for busy in [0, 1] {
        let world = World::new().await;
        for team in &world.teams {
            world.busy(team).await;
        }
        let idle = &world.teams[1 - busy];
        for name in ["shop", "blog"] {
            let project = ProjectId::parse(&format!("prj_{name}_{idle}")).unwrap();
            world.state.metrics.forget_project(&project);
        }
        assert_eq!(world.errors_of_a_pass().await, []);
        let (busy, own) = (&world.teams[busy], format!("srv_own_{}", world.teams[busy]));
        let why = "'s apps used 90%, 90% and 90% of its 2 processors in the last 3 minutes, above 80%; ";
        let entries = world.state.activity.recent(busy, 50).await.unwrap();
        let [entry] = entries.as_slice() else { panic!("{busy}: {entries:?}") };
        assert!(entry.why.starts_with(&format!("{own}{why}")), "{entry:?}");
        assert_eq!(world.log(idle).await, [""; 0], "{idle} did nothing");
        let moving = world.state.servers.moving().await.unwrap();
        assert_eq!(moving.iter().map(|one| one.from.as_str()).collect::<Vec<_>>(), [own]);
    }
}
