//! Moves of apps no agent sees (`specs/tla/UnroutedMoves.tla`), and of one its target never runs.

use std::time::Duration;

use weft_adapter_fakes::{MemoryAbuse, MemoryDeployments};
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::moves::busy;
use weft_domain::{BuildEnd, Revision};
use weft_ports::AbuseStore;

use super::stops::told_by_the_next_turn;
use super::*;
use crate::deployments::Deployments;
use crate::unrouted_moves::{Unrouted, unrouted_of};

struct Apps {
    world: World,
    abuse: MemoryAbuse,
}

fn nothing_deployed() -> Apps {
    Apps { world: pool(), abuse: MemoryAbuse::default() }
}

/// `pool()`: srv_1 runs `docs` and `shop`, both live, `docs` from a commit.
fn live() -> Apps {
    let apps = nothing_deployed();
    apps.deployed("docs", Some("a"), Some(BuildEnd::Ready));
    apps.deployed("shop", Some("b"), Some(BuildEnd::Ready));
    apps
}

/// The same, but `docs`'s first deployment ended as `end`, or is still building.
fn first_deploy(end: Option<BuildEnd>) -> Apps {
    let apps = nothing_deployed();
    apps.deployed("docs", Some("a"), end);
    apps.deployed("shop", Some("b"), Some(BuildEnd::Ready));
    apps
}

impl Apps {
    fn of(&self) -> Deployments<'_, MemoryDeployments, SequentialIds, ManualClock> {
        Deployments { store: &self.world.deployments, ids: &self.world.ids, clock: &self.world.clock }
    }

    /// A deployment of `name`'s main branch, from the commit `from` or a folder, its build ended as `end`.
    fn deployed(&self, name: &str, from: Option<&str>, end: Option<BuildEnd>) {
        self.deployed_on("main", name, from, end);
    }

    /// The same of its branch `branch`.
    fn deployed_on(&self, branch: &str, name: &str, from: Option<&str>, end: Option<BuildEnd>) -> Revision {
        let projects = block_on(self.world.projects.list(&self.world.team)).unwrap();
        let project = projects.iter().find(|p| p.id.as_str() == name).unwrap();
        let commit = from.map(|digit| digit.repeat(40));
        let started = block_on(self.of().start(project, branch, commit)).unwrap();
        let Some(end) = end else { return started };
        block_on(self.of().finish(&project.id, &started.id, end, Vec::new(), None, None)).unwrap()
    }

    fn take_down(&self, name: &str) {
        let project = ProjectId::parse(name).unwrap();
        let (by, at) = (TakenDownBy::Operator, self.world.clock.now());
        block_on(self.abuse.take_down(&Takedown { project, by, reason: "phishing".to_owned(), at })).unwrap();
    }

    /// One turn of the loop, as the control plane takes it.
    fn turn(&self) -> bool {
        let unrouted =
            Unrouted { deployments: &self.world.deployments, abuse: &self.abuse, bucket: &self.world.bucket };
        let carried = block_on(self.world.moving().carry_unrouted(unrouted)).unwrap();
        self.world.step() || carried
    }

    fn busy(&self, id: &str) -> bool {
        busy(&server(id), &block_on(self.world.servers.moving()).unwrap())
    }
}

/// The look at all the team's moves found it taken down; its own turn asks again (`must-fail-again` of
/// `specs/tla/UnroutedMoves.tla`).
#[test]
fn an_app_put_back_between_the_look_and_its_turn_is_left_to_the_agents() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.take_down("docs");
    apps.abuse.put_back_once_read(&docs.project);
    assert!(!apps.turn());
    assert_eq!(block_on(apps.abuse.takedown_of(&docs.project)).unwrap(), None, "the look came first");
    assert_eq!((apps.world.phase(&docs.id), apps.world.where_is("docs")), (docs.phase, "srv_1".to_owned()));
}

/// Production serves an older deployment than the newest of its branch, which is all the look reads (`routed`): it finds
/// nothing that production routes, and the app's own turn finds what it serves.
#[test]
fn a_production_rolled_back_to_an_older_deployment_is_left_to_the_agents() {
    let apps = nothing_deployed();
    apps.deployed("shop", Some("b"), Some(BuildEnd::Ready));
    let project = ProjectId::parse("docs").unwrap();
    let preview = apps.deployed_on("feature", "docs", Some("a"), Some(BuildEnd::Ready));
    // Production's own builds of that preview, made as it was promoted twice: neither has the branch's name.
    let builds = [(); 2].map(|()| {
        let build = block_on(apps.of().start_promoted(&preview)).unwrap();
        block_on(apps.of().finish(&project, &build.id, BuildEnd::Ready, Vec::new(), None, None)).unwrap();
        build
    });
    let back = block_on(apps.of().rollback(&project)).unwrap();
    assert_eq!(back.id, builds[0].id);
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let named = block_on(unrouted_of(std::slice::from_ref(&docs), &apps.world.deployments, &apps.abuse));
    assert_eq!(named.unwrap(), [&docs], "the look takes it for one nothing routes");
    assert!(!apps.turn());
    assert_eq!((apps.world.phase(&docs.id), apps.world.where_is("docs")), (docs.phase, "srv_1".to_owned()));
}

#[test]
fn the_look_names_the_unrouted_of_any_teams_moves_and_asks_nothing_for_none() {
    let apps = live();
    apps.take_down("shop");
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let of = |project: &str, environment| {
        let project = ProjectId::parse(project).unwrap();
        Move { project, environment, team: TeamId::parse("another").unwrap(), ..docs.clone() }
    };
    let look = |moves: &[Move]| {
        let named = block_on(unrouted_of(moves, &apps.world.deployments, &apps.abuse)).unwrap();
        named.into_iter().map(|m| (m.project.to_string(), m.environment)).collect::<Vec<_>>()
    };
    let before = apps.world.deployments.times_read();
    apps.abuse.put_back_once_read(&ProjectId::parse("shop").unwrap());
    assert_eq!(look(&[]), []);
    assert_eq!(apps.world.deployments.times_read(), before);
    // Still down, so the takedowns were not read either. And a project with two moves is looked at for each.
    let (production, preview) = (EnvTarget::Production, EnvTarget::Preview);
    let moves = [docs.clone(), of("docs", preview), of("shop", production), of("wiki", production)];
    let named = [("docs", preview), ("shop", production), ("wiki", production)];
    assert_eq!(look(&moves), named.map(|(project, app)| (project.to_owned(), app)));
}

/// A drain of srv_1 began with `docs`, which no agent sees: it goes, and `shop`'s move is booked in the same turn.
fn moves_docs_then_shop(apps: &Apps, why: &str) {
    let world = &apps.world;
    let docs = world.drain("srv_1").unwrap().moving.unwrap();
    assert_eq!((docs.project.as_str(), world.where_is("docs").as_str()), ("docs", "srv_1"));
    assert!(apps.turn());
    assert_eq!((world.phase(&docs.id), world.where_is("docs")), (MovePhase::Done, docs.to.to_string()));
    let said =
        format!("drain: moved docs's production from srv_1 to {} (nothing of it runs: {why})", docs.to);
    assert!(world.log().contains(&said), "{:?}", world.log());
    let next = block_on(world.servers.moving()).unwrap();
    assert_eq!(
        next.iter().map(|m| (m.project.as_str(), m.phase)).collect::<Vec<_>>(),
        [("shop", MovePhase::Booked)]
    );
    apps.turn();
    assert_eq!(world.phase(&next[0].id), MovePhase::Booked, "shop is live: its agents take it from here");
}

#[test]
fn a_drain_takes_an_app_whose_first_build_failed_and_goes_on_with_the_next() {
    let apps = first_deploy(Some(BuildEnd::Failed("npm ci exited with 1".to_owned())));
    moves_docs_then_shop(&apps, "it has no deployment that worked");
}

#[test]
fn a_drain_takes_an_app_the_operator_took_down() {
    let apps = live();
    apps.take_down("docs");
    moves_docs_then_shop(&apps, "it is taken down");
}

#[test]
fn a_first_build_under_way_is_waited_for() {
    let apps = first_deploy(None);
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.turn();
    assert_eq!(apps.world.phase(&docs.id), MovePhase::Booked, "it may work, and be on srv_1");
}

#[test]
fn an_app_taken_down_after_the_switch_ends_its_move_and_frees_both_servers() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let to = docs.to.to_string();
    apps.world.report(&to, &docs.id, MoveStep::Staged);
    apps.world.report("srv_1", &docs.id, MoveStep::Stopped);
    assert!(apps.busy("srv_1") && apps.busy(&to));
    apps.take_down("docs");
    let unrouted =
        Unrouted { deployments: &apps.world.deployments, abuse: &apps.abuse, bucket: &InBucket::NoBucket };
    assert!(block_on(apps.world.moving().carry_unrouted(unrouted)).unwrap());
    assert_eq!((apps.world.phase(&docs.id), apps.world.where_is("docs")), (MovePhase::Done, to.clone()));
    assert!(!apps.busy("srv_1") && !apps.busy(&to));
}

/// Put back, a folder's deployment has nothing to be built from but what srv_1 has.
#[test]
fn an_app_taken_down_whose_only_build_is_on_its_server_stays_there_unless_a_bucket_holds_it() {
    for bucket in [InBucket::NoBucket, InBucket::NotYet, InBucket::Held] {
        let mut apps = live();
        apps.world.bucket = bucket;
        let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
        apps.deployed("docs", None, Some(BuildEnd::Ready));
        apps.take_down("docs");
        assert!(apps.turn());
        if bucket == InBucket::Held {
            assert_eq!(apps.world.where_is("docs"), docs.to.to_string());
            continue;
        }
        assert_eq!(
            (apps.world.phase(&docs.id), apps.world.where_is("docs")),
            (MovePhase::Cancelled, "srv_1".to_owned())
        );
        assert_eq!(
            apps.world.standing("srv_1"),
            Standing::Active,
            "as an app that fits nowhere stops a drain"
        );
        let said = apps.world.log().last().unwrap().clone();
        assert!(said.contains("only srv_1 has the build of the folder it came from"), "{said}");
    }
}

/// Cancelled, its move would stop the drain, and say that srv_1 alone has a build the bucket may keep.
#[test]
fn an_app_taken_down_waits_while_the_bucket_cannot_be_asked() {
    let mut apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.deployed("docs", None, Some(BuildEnd::Ready));
    apps.take_down("docs");
    let said = apps.world.log();
    apps.world.bucket = InBucket::Unknown;
    assert!(!apps.turn());
    assert_eq!((apps.world.phase(&docs.id), apps.world.standing("srv_1")), (docs.phase, Standing::Draining));
    assert_eq!(apps.world.log(), said);
    apps.world.bucket = InBucket::Held;
    assert!(apps.turn());
    assert_eq!(apps.world.where_is("docs"), docs.to.to_string());
}

/// docs is taken down and leaves srv_1, and nothing was deployed of blog, which leaves srv_3.
fn two_to_carry() -> (Apps, Move, Move) {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.take_down("docs");
    apps.world.connected("srv_4", 2048);
    apps.world.runs("blog", "srv_3");
    let (id, project) = (MoveId::parse("mov_z_blog").unwrap(), ProjectId::parse("blog").unwrap());
    let blog = Move { id, project, from: server("srv_3"), to: server("srv_4"), ..docs.clone() };
    assert!(block_on(apps.world.servers.book(blog.clone())).unwrap());
    (apps, docs, blog)
}

/// As a row a newer release wrote does not read back to this one: docs waits for it, and blog does not.
#[test]
fn an_app_whose_production_does_not_read_back_waits_and_the_next_is_carried_on() {
    let (apps, docs, blog) = two_to_carry();
    apps.world.deployments.unread_alias(&docs.project, true);
    assert!(apps.turn(), "the turn goes on to its end");
    assert_eq!((apps.world.phase(&blog.id), apps.world.where_is("blog")), (MovePhase::Done, "srv_4".into()));
    let said = apps.world.log();
    assert!(!apps.turn(), "nothing is guessed of docs");
    assert_eq!((apps.world.phase(&docs.id), apps.world.where_is("docs")), (docs.phase, "srv_1".into()));
    assert_eq!((apps.world.standing("srv_1"), apps.world.log()), (Standing::Draining, said));
    apps.world.deployments.unread_alias(&docs.project, false);
    assert!(apps.turn());
    assert_eq!(apps.world.where_is("docs"), docs.to.to_string());
}

/// The previews go by their branches alone, so what production serves keeps none of them waiting.
#[test]
fn the_previews_of_an_app_whose_production_does_not_read_back_are_carried_on() {
    let (apps, docs, blog) = two_to_carry();
    let previews = Move {
        id: MoveId::parse("mov_z_previews").unwrap(),
        project: docs.project.clone(),
        environment: EnvTarget::Preview,
        from: server("srv_5"),
        to: server("srv_6"),
        memory_mb: 256,
        ..blog
    };
    for id in ["srv_5", "srv_6"] {
        apps.world.connected(id, 2048);
        let previews = weft_domain::ServerLabel::parse_set("preview").unwrap();
        block_on(apps.world.servers.label(&apps.world.team, &server(id), previews)).unwrap();
    }
    let placement = Placement {
        project: docs.project.clone(),
        environment: EnvTarget::Preview,
        server: previews.from.clone(),
        memory_mb: 256,
        placed_at: apps.world.clock.now(),
    };
    block_on(apps.world.servers.place(placement)).unwrap();
    assert!(block_on(apps.world.servers.book(previews.clone())).unwrap());
    apps.world.deployments.unread_alias(&docs.project, true);
    assert!(apps.turn());
    assert_eq!([&previews.id, &docs.id].map(|id| apps.world.phase(id)), [MovePhase::Done, docs.phase]);
}

#[test]
fn a_store_that_does_not_answer_fails_the_turn_and_carries_nothing() {
    let (apps, docs, blog) = two_to_carry();
    // The look at them all is answered, and then docs's own deployments.
    for reads in [0, 5] {
        match reads {
            0 => apps.world.deployments.fail_reads(true),
            reads => apps.world.deployments.fail_reads_after(reads),
        }
        let unrouted =
            Unrouted { deployments: &apps.world.deployments, abuse: &apps.abuse, bucket: &apps.world.bucket };
        let failed = block_on(apps.world.moving().carry_unrouted(unrouted)).unwrap_err().to_string();
        assert!(failed.contains("the connection was lost"), "{reads}: {failed}");
        assert_eq!([&docs, &blog].map(|m| apps.world.phase(&m.id)), [docs.phase, blog.phase], "{reads}");
        apps.world.deployments.fail_reads(false);
    }
}

#[test]
fn a_move_whose_target_never_runs_the_app_goes_on_after_a_quarter_of_an_hour() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let to = docs.to.to_string();
    apps.world.report(&to, &docs.id, MoveStep::Staged);
    apps.world.report("srv_1", &docs.id, MoveStep::Stopped);
    let calls_in = || {
        for id in ["srv_1", "srv_2", "srv_3"] {
            apps.world.connected(id, 4096);
        }
    };
    apps.world.clock.advance(Duration::from_secs(14 * 60));
    calls_in();
    apps.turn();
    assert_eq!(apps.world.phase(&docs.id), MovePhase::Switched, "it may be slow to start");
    apps.world.clock.advance(Duration::from_secs(60));
    calls_in();
    assert!(apps.turn());
    assert_eq!(apps.world.phase(&docs.id), MovePhase::Started);
    assert!(!apps.busy(&to), "it takes other moves");
    let said = apps.world.log();
    let line = format!(
        "drain: docs's production moved to {to}, where it has not started (15 minutes since it left srv_1; its logs say why)"
    );
    assert!(said.contains(&line), "{said:?}");
}

/// Each is told by the turn after the one that could not (`told_by_the_next_turn`): the last step of a move that no agent
/// sees, and that of one whose target never says it runs the app.
#[test]
fn a_move_taken_through_or_never_started_goes_on_only_once_the_log_can_say_so() {
    let apps = live();
    let world = &apps.world;
    let docs = world.drain("srv_1").unwrap().moving.unwrap();
    let to = docs.to.to_string();
    assert!(
        world.report(&to, &docs.id, MoveStep::Staged) && world.report("srv_1", &docs.id, MoveStep::Stopped)
    );
    assert!(world.lead(LedBy::Anything));
    world.clock.advance(Duration::from_secs(15 * 60));
    for id in ["srv_1", "srv_2", "srv_3"] {
        world.connected(id, 4096);
    }
    let not_started = block_on(world.servers.find_move(&docs.id)).unwrap().unwrap();
    let told = told_by_the_next_turn(world, &docs.id, || {
        let overdue = block_on(world.servers.find_move(&docs.id)).unwrap().unwrap();
        if overdue.phase == not_started.phase {
            block_on(world.moving().start_unreported(&overdue))
        } else {
            Ok(false)
        }
    });
    assert!(
        told.starts_with(&format!("drain: docs's production moved to {to}, where it has not started (")),
        "{told}"
    );
    assert_eq!(world.phase(&docs.id), MovePhase::Started);
    apps.take_down("docs");
    let told = told_by_the_next_turn(world, &docs.id, || {
        let bucket = &InBucket::NoBucket;
        let unrouted = Unrouted { deployments: &world.deployments, abuse: &apps.abuse, bucket };
        block_on(world.moving().carry_unrouted(unrouted))
    });
    assert_eq!(
        told,
        format!("drain: moved docs's production from srv_1 to {to} (nothing of it runs: it is taken down)")
    );
    assert_eq!(world.phase(&docs.id), MovePhase::Done);
}

#[path = "only_builds_tests.rs"]
mod only_builds;
