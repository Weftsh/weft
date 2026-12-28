//! Rows a pass read a while ago (decision 1240): how old they may be when a look goes by them, asked as it begins and
//! again before it weighs the pool.

use std::slice::from_ref;
use std::sync::Arc;

use weft_domain::{CustomDomain, MemoryFigure, Move, Spread, machine_name};
use weft_ports::{DomainStore, MoveStore, ProviderError, SpreadStore};
use weft_testkit::gone_projects::{booking, spreading};
use weft_testkit::job_queue::build_job;
use weft_testkit::project_store::project;

use super::*;
use crate::autoscale_reads::{AppRows, OLD_AFTER, PoolRows};

/// Just short of `OLD_AFTER`.
const FRESH: Duration = Duration::from_millis(4_999);

/// A person drains `server`.
fn drained(servers: &MemoryServers, server: &ServerId) {
    assert!(block_on(servers.stand(server, Standing::Active, Standing::Draining, false)).unwrap());
}

impl World {
    /// What a pass reads now, this team's part.
    fn read(&self) -> PoolRows {
        let teams = [TeamId::parse("team_other").unwrap(), self.team.clone()];
        block_on(self.read_at(&self.clock, &teams)).unwrap().of(&self.team)
    }

    async fn read_at(&self, clock: &ManualClock, teams: &[TeamId]) -> Result<PoolRows, AutoscaleError> {
        PoolRows::read(&self.clouds, &self.servers, &self.activity, clock, teams).await
    }

    /// `read_at`, with where apps are, as a pass reads it.
    pub(super) async fn read_with_apps(&self, teams: &[TeamId]) -> Result<PoolRows, AutoscaleError> {
        let since = self.clock.now();
        let spreads = self.servers.spreads().await?;
        let rows = self.read_at(&self.clock, teams).await?;
        let apps = AppRows::read(&self.projects, &self.servers, spreads, teams).await?;
        Ok(rows.with_apps(apps, since))
    }

    /// `read_with_apps`, with what waits, what is pinned, and the edges, as a pass reads them.
    pub(super) async fn read_with_edges(&self, teams: &[TeamId]) -> Result<PoolRows, AutoscaleError> {
        let (domains, servers, jobs) = (&self.domains, &self.servers, &self.jobs);
        let rows = self.read_with_apps(teams).await?;
        let rows = rows.with_pins_and_waiting(domains, servers, false, jobs, &self.clock).await?;
        Ok(rows.with_edges(servers, teams).await?)
    }

    /// A build of `team`'s new app `name`, which needs 2048 MB, waits for a server.
    fn waits(&self, team: &TeamId, name: &str) {
        let mut app = project(&format!("prj_{name}"), team.as_str(), &format!("app-{name}"));
        app.memory.production = MemoryFigure::parse("2048").unwrap();
        let mut job = build_job(&format!("job_{name}"), &format!("rev_{name}"), 1);
        let JobKind::Build { project, .. } = &mut job.kind else { panic!("{job:?}") };
        project.clone_from(&app.id);
        block_on(self.projects.create(app)).unwrap();
        block_on(self.jobs.enqueue(job)).unwrap();
    }

    /// `team` has `srv_own_*`, `srv_to_*` and `srv_spread_*`. The first runs `[mover, spreads, stray]` MB: an app booked to
    /// move to the second, one that spreads to the third, and one of a project that no store has.
    async fn runs_everywhere(&self, team: &TeamId, [mover, spreads, stray]: [u64; 3]) {
        let now = self.clock.now();
        let [own, to, third] = ["own", "to", "spread"].map(|name| id(&format!("srv_{name}_{team}")));
        for server in [&own, &to, &third] {
            let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(4096)) };
            assert!(self.servers.seen(server, team, &report, now).await.unwrap());
        }
        let [mover, spreads, _] =
            [("mover", mover), ("spreads", spreads), ("stray", stray)].map(|(name, mb)| {
                let app = ProjectId::parse(&format!("prj_{name}_{team}")).unwrap();
                if name != "stray" {
                    block_on(self.projects.create(project(app.as_str(), team.as_str(), name))).unwrap();
                }
                let placed = Placement {
                    project: app,
                    environment: EnvTarget::Production,
                    server: own.clone(),
                    memory_mb: mb,
                    placed_at: now,
                };
                block_on(self.servers.place_regardless(placed.clone())).unwrap();
                placed
            });
        let spread = Spread { team: team.clone(), server: third, ..spreading(&spreads.project) };
        assert!(self.servers.spread(spread, Timestamp::from_millis(0)).await.unwrap());
        let moving =
            Move { team: team.clone(), from: own, to, memory_mb: mover.memory_mb, ..booking(&mover.project) };
        assert!(self.servers.book(moving).await.unwrap());
    }
}

/// The pool holds more than it needs: a look that knows the server for a drained one destroys it, and one that takes it
/// for active has its drain refused by the store, and says nothing.
#[test]
fn a_look_goes_by_the_rows_it_is_handed_until_they_are_five_seconds_old() {
    assert_eq!(OLD_AFTER, Duration::from_secs(5));
    for (passed, read_again) in [(FRESH, false), (OLD_AFTER, true)] {
        let world = World::new(4096, "2", ScalingMode::On);
        let made = world.made_and_called_in(4096);
        let rows = world.read();
        drained(&world.servers, &made.id);
        world.clock.advance(passed);
        // The read of the team's edge as the server is destroyed is none of its servers.
        let before = world.clouds.looks();
        let again = || world.read_at(&world.clock, from_ref(&world.team));
        let looked =
            block_on(world.autoscaling().tick_on(&rows, again, |_| Some(&world.cloud), &test_release()))
                .unwrap();
        let said: Vec<&str> = looked.wrote.iter().map(|entry| entry.what.as_str()).collect();
        let destroyed = format!("destroyed {} in hetzner", made.id);
        let expected: &[&str] = if read_again { &[&destroyed] } else { &[] };
        assert_eq!((said.as_slice(), looked.failed.len()), (expected, 0), "after {passed:?}");
        assert_eq!(world.clouds.looks() - before, usize::from(read_again), "after {passed:?}");
    }
}

/// `team_other` has a server of its own and one Weft made, which runs no apps: its own look drains that one, and
/// destroys it once it drains. Handed a read of both teams, this team's look does nothing to it.
#[test]
fn a_look_leaves_another_teams_servers_alone_in_the_rows_it_is_handed() {
    for standing in [Standing::Active, Standing::Draining] {
        let world = World::new(4096, "2", ScalingMode::On);
        let other = TeamId::parse("team_other").unwrap();
        let teams = [other.clone(), world.team.clone()];
        let theirs = Autoscaling { team: &other, ..world.autoscaling() };
        let (clouds, kind) = (theirs.cloud(), CloudKind::Hetzner);
        block_on(clouds.connect(&world.cloud, kind, "fra1", "2", "provider-token")).unwrap();
        block_on(clouds.set_scaling(kind, ScalingMode::On)).unwrap();
        let (made, _) = block_on(clouds.create_server(&world.cloud, kind, &test_release(), None)).unwrap();
        let report = AgentReport::new("0.1.0", Some(4096));
        for server in [&id("srv_theirs"), &made.id] {
            assert!(block_on(world.servers.seen(server, &other, &report, world.clock.now())).unwrap());
        }
        if standing == Standing::Draining {
            drained(&world.servers, &made.id);
        }
        let stands = || {
            let servers = block_on(world.servers.list(&other)).unwrap();
            servers.into_iter().find(|server| server.id == made.id).unwrap().standing
        };
        let rows = block_on(world.read_at(&world.clock, &teams)).unwrap();
        let look = |team: &TeamId| {
            let autoscaling = Autoscaling { team, ..world.autoscaling() };
            let again = || world.read_at(&world.clock, &teams);
            let looked = block_on(autoscaling.tick_on(&rows, again, |_| Some(&world.cloud), &test_release()));
            let looked = looked.unwrap();
            assert_eq!(looked.failed, [""; 0], "{standing:?}");
            looked.wrote.into_iter().map(|entry| entry.what).collect::<Vec<_>>()
        };
        assert_eq!(look(&world.team), [""; 0], "{standing:?}");
        assert_eq!(
            (stands(), world.machines()),
            (standing, 1),
            "a destroy that is asked for takes the machine"
        );
        // The same rows have its own team act on it.
        let own = look(&other);
        assert!(own.len() == 1 && own[0].contains(made.id.as_str()), "{standing:?}: {own:?}");
        assert_ne!(stands(), standing);
    }
}

/// A clock set back since says nothing of how old the rows are.
#[test]
fn rows_from_after_now_are_read_again() {
    let world = World::new(4096, "2", ScalingMode::On);
    let rows = world.read();
    let earlier = ManualClock::at(world.clock.now().as_millis() - 1);
    let before = world.clouds.looks();
    block_on(rows.fresh(&earlier, || world.read_at(&earlier, from_ref(&world.team)))).unwrap();
    assert_eq!(world.clouds.looks() - before, 1);
}

/// The upkeep asks a cloud to destroy a retired server, which takes `passed` and is refused, so it changed nothing and the
/// pool is weighed: by then a person has drained another server.
#[test]
fn the_pool_is_weighed_by_rows_read_again_where_the_upkeep_took_five_seconds() {
    for (passed, read_again) in [(FRESH, false), (OLD_AFTER, true)] {
        let world = World::new(4096, "4", ScalingMode::On);
        let (kept, made) = (world.made_and_called_in(4096), world.made_and_called_in(4096));
        drained(&world.servers, &kept.id);
        assert!(block_on(world.servers.retire(&kept.id)).unwrap());
        let busy = ProviderError::Unavailable("timed out".to_owned());
        world.cloud.refuse_to_destroy(&machine_name(&kept.id), busy);
        let clock = Arc::new(ManualClock::at(world.clock.now().as_millis()));
        let rows = world.read();
        // The next read is of the team's edge, just before the cloud is asked: its answer comes `passed` later.
        let (later, id) = (Arc::clone(&clock), made.id.clone());
        world.servers.after_the_next_look(move |servers| {
            later.advance(passed);
            drained(servers, &id);
        });
        let autoscaling = Autoscaling { clock: &*clock, ..world.autoscaling() };
        let again = || world.read_at(&clock, from_ref(&world.team));
        let looked =
            block_on(autoscaling.tick_on(&rows, again, |_| Some(&world.cloud), &test_release())).unwrap();
        assert_eq!(looked.failed, [""; 0], "after {passed:?}");
        assert!(looked.wrote[0].what.starts_with(&format!("retired {}, which", kept.id)), "{looked:?}");
        let rest: Vec<&str> = looked.wrote[1..].iter().map(|entry| entry.what.as_str()).collect();
        let destroyed = format!("destroyed {} in hetzner", made.id);
        let expected: &[&str] = if read_again { &[&destroyed] } else { &[] };
        assert_eq!(rest, expected, "after {passed:?}");
    }
}

/// Rows read again after a slow upkeep brought back what the upkeep had taken out: the entry on a server that still
/// stands then hid the pool's last one, which was written, and mailed, once more.
#[test]
fn what_was_said_of_the_pool_is_not_said_again_after_a_slow_upkeep() {
    let held = "held at the limit of 1 server in hetzner: raise it with `weft clouds limit hetzner 3`";
    let cases = [(ScalingMode::On, "1", held), (ScalingMode::DryRun, "4", "would add a server in hetzner")];
    for (mode, limit, of_the_pool) in cases {
        for passed in [FRESH, OLD_AFTER] {
            let world = World::new(1024, limit, mode);
            world.confirm_an_address();
            let kept = world.made_and_called_in(512);
            world.place("prj_1", 1000);
            world.place("prj_2", 900);
            assert_eq!(world.tick().map(|entry| entry.what).as_deref(), Some(of_the_pool));
            assert_eq!(world.alerts().len(), usize::from(mode == ScalingMode::On));
            drained(&world.servers, &kept.id);
            assert!(block_on(world.servers.retire(&kept.id)).unwrap());
            let busy = ProviderError::Unavailable("timed out".to_owned());
            world.cloud.refuse_to_destroy(&machine_name(&kept.id), busy);
            let clock = Arc::new(ManualClock::at(world.clock.now().as_millis()));
            let look = || {
                let rows = block_on(world.read_at(&clock, from_ref(&world.team))).unwrap();
                // The next read is of the team's edge, just before the cloud is asked: its answer comes `passed` later.
                let later = Arc::clone(&clock);
                world.servers.after_the_next_look(move |_| later.advance(passed));
                let autoscaling = Autoscaling { clock: &*clock, ..world.autoscaling() };
                let again = || world.read_at(&clock, from_ref(&world.team));
                let looked =
                    block_on(autoscaling.tick_on(&rows, again, |_| Some(&world.cloud), &test_release()))
                        .unwrap();
                assert_eq!(looked.failed, [""; 0], "{mode:?} after {passed:?}");
                looked.wrote.into_iter().map(|entry| entry.what).collect::<Vec<_>>()
            };
            let first = look();
            let stands = format!("retired {}, which hetzner has not destroyed yet", kept.id);
            assert!(
                first.len() == 1 && first[0].starts_with(&stands),
                "{mode:?} after {passed:?}: {first:?}"
            );
            assert_eq!(look(), [""; 0], "{mode:?} after {passed:?}");
            assert_eq!(world.alerts(), [""; 0], "{mode:?} after {passed:?}");
        }
    }
}

/// They hold every looked-at team's sealed tokens, which no line of a log may.
#[test]
fn rows_never_print_what_they_hold() {
    let world = World::new(4096, "2", ScalingMode::On);
    let rows = world.read();
    let [account] = rows.accounts.as_slice() else { panic!("one account") };
    let (token, said) = (format!("{:?}", account.sealed_token), format!("{rows:?}"));
    assert!(!account.sealed_token.is_empty() && !said.contains(&token), "{said}");
    assert_eq!(said, format!("PoolRows {{ read_at: {:?}, .. }}", world.clock.now()));
}

/// The project of the other team's is on a server that no record names: it is still that team's by its project.
#[test]
fn each_team_is_handed_its_own_apps_and_its_pool_has_their_room_alone() {
    let world = World::new(4096, "2", ScalingMode::On);
    let teams = ["team_a", "team_b"].map(|id| TeamId::parse(id).unwrap());
    let sizes = [[600, 1000, 50], [700, 1100, 60]];
    for (team, sizes) in teams.iter().zip(sizes) {
        block_on(world.runs_everywhere(team, sizes));
        block_on(world.projects.create(project(&format!("prj_away_{team}"), team.as_str(), "away"))).unwrap();
        let away = Placement {
            project: ProjectId::parse(&format!("prj_away_{team}")).unwrap(),
            environment: EnvTarget::Production,
            server: id("srv_nobodys"),
            memory_mb: 512,
            placed_at: world.clock.now(),
        };
        block_on(world.servers.place_regardless(away)).unwrap();
    }
    let rows = block_on(world.read_with_apps(&teams)).unwrap();
    let one = block_on(world.read_with_apps(from_ref(&teams[0]))).unwrap().apps.unwrap();
    assert!(one.projects.len() == 3 && one.projects.iter().all(|p| p.team == teams[0]), "{:?}", one.projects);
    for (team, [mover, spreads, stray]) in teams.iter().zip(sizes) {
        let part = rows.of(team);
        let of = |name: &str| format!("prj_{name}_{team}");
        let apps = part.apps.as_ref().unwrap();
        let mut placed: Vec<_> = apps.placements.iter().map(|p| p.project.to_string()).collect();
        placed.sort();
        assert_eq!(placed, ["away", "mover", "spreads", "stray"].map(of), "{team}");
        let mut known: Vec<_> = apps.projects.iter().map(|p| p.id.to_string()).collect();
        known.sort();
        assert_eq!(known, ["away", "mover", "spreads"].map(of), "{team}");

        let autoscaling = Autoscaling { team, ..world.autoscaling() };
        let (_, whereabouts) = block_on(autoscaling.located(part.apps)).unwrap();
        let now = world.clock.now();
        let pool = pool_of(0, &[], &part.records, &whereabouts, None, Waiting::default(), now);
        let servers: Vec<_> =
            pool.servers.iter().map(|s| (s.id.to_string(), s.memory_reserved_mb, s.apps)).collect();
        let on = |name: &str| format!("srv_{name}_{team}");
        let expected =
            [(on("own"), mover + spreads + stray, 3), (on("spread"), spreads, 1), (on("to"), mover, 0)];
        assert_eq!(servers, expected);
        assert_eq!(pool.spreads.iter().map(|s| s.server.to_string()).collect::<Vec<_>>(), [on("spread")]);
        assert_eq!(pool.under_way.len(), 1, "{team}: {:?}", pool.under_way);
        let alone = block_on(autoscaling.moving().whereabouts()).unwrap();
        assert_eq!(alone.placements, whereabouts.placements, "read for {team} alone");
        assert_eq!((alone.spreads, alone.moving), (whereabouts.spreads, whereabouts.moving), "{team}");
    }
}

/// The app that filled the pool is deleted after the pass read it.
#[test]
fn a_look_goes_by_where_apps_were_until_that_is_five_seconds_old() {
    for (passed, read_again) in [(FRESH, false), (OLD_AFTER, true)] {
        let world = World::new(1024, "2", ScalingMode::On);
        world.place("prj_1", 1000);
        let rows = block_on(world.read_with_apps(from_ref(&world.team))).unwrap();
        world.servers.forget_project(&ProjectId::parse("prj_1").unwrap());
        world.clock.advance(passed);
        let again = || world.read_with_apps(from_ref(&world.team));
        let looked =
            block_on(world.autoscaling().tick_on(&rows, again, |_| Some(&world.cloud), &test_release()))
                .unwrap();
        assert_eq!((looked.wrote.len(), looked.failed.len()), (usize::from(!read_again), 0), "{looked:?}");
        assert_eq!(world.machines(), usize::from(!read_again), "after {passed:?}");
    }
}

/// Builds of the two teams wait in turn. A look needs no store for what was read, so this asks ones with nothing in them.
#[test]
fn each_team_is_handed_what_waits_in_its_order_and_what_its_own_domains_pin() {
    let world = World::new(4096, "2", ScalingMode::On);
    let teams = ["team_b", "team_a", "team_none"].map(|id| TeamId::parse(id).unwrap());
    for (i, team) in [0, 1, 1, 0, 1].map(|of| &teams[of]).into_iter().enumerate() {
        // Named against the order they wait in.
        world.waits(team, &format!("{}", 9 - i));
    }
    for (team, app) in teams.iter().zip(["prj_9", "prj_8"]) {
        let domain = CustomDomain::parse(&format!("{team}.example").replace('_', "-"), &[]).unwrap();
        block_on(world.domains.add(&ProjectId::parse(app).unwrap(), &domain)).unwrap();
    }
    let rows = block_on(world.read_with_edges(&teams)).unwrap();
    let nothing = MemoryJobs::default();
    let waits: [&[&str]; 3] = [&["job_9", "job_6"], &["job_8", "job_7", "job_5"], &[]];
    let pins: [&[&str]; 3] = [&["prj_9"], &["prj_8"], &[]];
    for ((team, waits), pins) in teams.iter().zip(waits).zip(pins) {
        let mut part = rows.of(team);
        let projects = part.apps.as_ref().unwrap().projects.clone();
        let jobs = block_on(part.waiting(&nothing, &projects, world.clock.now())).unwrap();
        assert_eq!(jobs.iter().map(|job| job.id.to_string()).collect::<Vec<_>>(), waits, "{team}");
        let pinned = part.apps.unwrap().pins.unwrap().pinned;
        assert_eq!(pinned.keys().map(ToString::to_string).collect::<Vec<_>>(), pins, "{team}");
    }
}

/// A build that fits nowhere starts to wait after the pass read.
#[test]
fn a_look_goes_by_what_waited_until_that_is_five_seconds_old() {
    for (passed, read_again) in [(FRESH, false), (OLD_AFTER, true)] {
        let world = World::new(1024, "2", ScalingMode::On);
        let report = AgentReport { takes_memory: true, ..AgentReport::new("0.5.0", Some(1024)) };
        assert!(
            block_on(world.servers.seen(&id("srv_own"), &world.team, &report, world.clock.now())).unwrap()
        );
        let rows = block_on(world.read_with_edges(from_ref(&world.team))).unwrap();
        world.waits(&world.team, "large");
        world.clock.advance(passed);
        let again = || world.read_with_edges(from_ref(&world.team));
        let looked =
            block_on(world.autoscaling().tick_on(&rows, again, |_| Some(&world.cloud), &test_release()))
                .unwrap();
        assert_eq!((looked.wrote.len(), looked.failed.len()), (usize::from(read_again), 0), "{looked:?}");
        assert_eq!(world.machines(), usize::from(read_again), "after {passed:?}");
    }
}

/// The other team's servers have room to spare: weighed with them, its pool would be steady.
#[test]
fn rows_read_again_for_many_teams_are_cut_down_to_the_one_looked_at() {
    let look = |others: &[TeamId]| {
        let world = World::new(1024, "2", ScalingMode::On);
        world.place("prj_1", 1000);
        block_on(world.runs_everywhere(&TeamId::parse("team_other").unwrap(), [600, 1000, 50]));
        let (rows, teams) = (world.read(), [from_ref(&world.team), others].concat());
        world.clock.advance(OLD_AFTER);
        let again = || world.read_with_apps(&teams);
        let on = |_| Some(&world.cloud);
        let looked = block_on(world.autoscaling().tick_on(&rows, again, on, &test_release())).unwrap();
        (looked.wrote, looked.failed)
    };
    let alone = look(&[]);
    assert_eq!((alone.0.len(), alone.1.len()), (1, 0), "{alone:?}");
    assert_eq!(look(&[TeamId::parse("team_other").unwrap()]), alone);
}
