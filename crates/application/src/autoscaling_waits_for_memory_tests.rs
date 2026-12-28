//! An app whose deploy waits for more memory than its server has is not the autoscaler's to move (decision 1846,
//! `BookForAutoscaler` in `specs/tla/AppMemory.tla`): the deploy would go live with what the app has.

use super::*;

impl World {
    /// The deploy of `name`'s production that waits.
    fn deploy_waits(&self, name: &str) -> JobId {
        let kind = JobKind::Build {
            project: ProjectId::parse(&format!("prj_{name}")).unwrap(),
            revision: RevisionId::parse(&format!("rev_{name}_next")).unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            branch: "main".to_owned(),
            environment: EnvTarget::Production,
            commit: None,
            root: None,
            pushed: false,
            again: None,
            ahead: false,
        };
        let id = JobId::parse(&format!("job_{name}_next")).unwrap();
        let job = Job { id: id.clone(), kind, lease: Lease::new(3, 10), created_at: self.clock.now() };
        block_on(self.jobs.enqueue(job)).unwrap();
        id
    }

    /// The next look, by the list the moves loop leaves of the apps on `server` in `short`.
    fn looks_with(&self, short: &[&str]) -> Option<Activity> {
        let placements = block_on(self.servers.placements()).unwrap();
        let listed = placements.into_iter().filter(|p| short.contains(&p.project.as_str()));
        let list: Vec<_> = listed.map(|placed| StillShort { placed, cancelled: Vec::new() }).collect();
        let looks = Autoscaling { still_short: &list, ..self.autoscaling() };
        let mut looked = block_on(looks.tick(|_| Some(&self.cloud), &test_release())).unwrap();
        assert!(looked.wrote.len() <= 1 && looked.failed.is_empty(), "{looked:?}");
        looked.wrote.pop()
    }

    /// What `clouds.list` says of why apps stay.
    fn why_apps_stay(&self) -> Vec<String> {
        let accounts = block_on(self.autoscaling().cloud().accounts()).unwrap();
        let said = block_on(self.autoscaling().stays(&accounts)).unwrap();
        said.into_values().flatten().collect()
    }

    /// The app on its way, where it goes, and with how much memory.
    fn moves(&self) -> Option<(String, String, u64)> {
        let moving = self.under_way()?;
        Some((moving.project.to_string(), moving.to.to_string(), moving.memory_mb))
    }
}

/// An account at its limit of one server, of 3900 MB, where shop has 2048 and api 512 and is set to 3000, which no server
/// can give it beside shop. The team's own has 1024 MB, all free: api would fit there with what it has.
fn api_grew() -> (World, ServerId) {
    let world = World::roomy("1", ScalingMode::On);
    world.confirm_an_address();
    let made = world.made_and_called_in(3900).id;
    world.reports(&made, 3900);
    let shop = weft_testkit::project_store::project("prj_shop", world.team.as_str(), "shop");
    block_on(world.projects.create(shop)).unwrap();
    world.is_set_to("prj_shop", 2048);
    world.place_on(&made, "prj_shop", 2048);
    world.serving("api", made.as_str(), Some("c0ffee"));
    world.is_set_to("prj_api", 3000);
    (world, made)
}

fn to_even_out() -> Option<(String, String, u64)> {
    Some(("prj_api".to_owned(), "srv_own".to_owned(), 512))
}

#[test]
fn it_stays_and_the_hold_at_the_limit_is_written_and_mailed() {
    let (world, made) = api_grew();
    world.deploy_waits("api");
    let stays = format!(
        "api's production stays on {made}, because its next deploy waits for more memory than {made} has for it."
    );
    let held = world.looks_with(&["prj_api"]).expect("it says that it holds");
    assert_eq!(world.moves(), None);
    assert!(!held.done && held.what.starts_with("held at the limit of 1 server in hetzner"), "{held:?}");
    assert!(held.why.starts_with("apps waiting for a server need 3000 MB"), "{}", held.why);
    assert!(held.why.ends_with(&stays), "{}", held.why);
    assert_eq!(world.alerts(), [held.what]);
    assert_eq!(world.looks_with(&["prj_api"]), None, "once");
    assert_eq!(world.why_apps_stay()[1..], [stays], "the list of accounts says the same");
}

/// It is set to more, and nothing waits for that yet: it goes with what it has, as before.
#[test]
fn an_app_set_to_more_with_no_deploy_waiting_moves_with_what_it_has() {
    let (world, _) = api_grew();
    assert_eq!(world.why_apps_stay(), Vec::<String>::new(), "it may go");
    assert!(world.tick().expect("it moves it").done);
    assert_eq!(world.moves(), to_even_out());
}

#[test]
fn once_nothing_of_it_waits_for_memory_the_next_look_moves_it() {
    type Ends = (&'static str, fn(&World, &ServerId, &JobId));
    let ends: [Ends; 4] = [
        ("its deploy ended", |world, made, job| {
            let closed = world.jobs.close(job, made, world.clock.now(), Ok(()));
            assert!(block_on(closed).unwrap().is_some());
        }),
        ("it is set to what fits", |world, _, _| world.is_set_to("prj_api", 1024)),
        ("its server has the room", |world, made, _| {
            world.reports(made, 5100);
            // Else api would make the team's own the fuller of the two.
            world.reports(&id("srv_own"), 1400);
        }),
        ("its server's agent takes no figures", |world, made, _| world.calling(made.as_str(), 3900)),
    ];
    for (case, end) in ends {
        let (world, made) = api_grew();
        let job = world.deploy_waits("api");
        assert_eq!((world.tick(), world.moves()), (None, None), "not until {case}");
        end(&world, &made, &job);
        world.tick();
        assert_eq!(world.moves(), to_even_out(), "{case}");
    }
}

/// A move of it was cancelled an hour ago, which would keep it for a day. That is not what keeps it now.
#[test]
fn says_that_its_deploy_waits_and_not_that_a_move_was_cancelled() {
    let (world, made) = api_grew();
    world.tick();
    world.cancel_it();
    let said = || world.why_apps_stay().join(" ");
    assert!(said().contains("was cancelled in the last 24 hours"), "{}", said());
    world.deploy_waits("api");
    assert!(said().ends_with(&format!("waits for more memory than {made} has for it.")), "{}", said());
    assert!(!said().contains("cancelled"), "{}", said());
}

/// api is the busier of the two on a busy server, and goes first where nothing of it waits.
#[test]
fn another_app_leaves_a_busy_server_in_its_place() {
    for (waits, goes) in [(false, "prj_api"), (true, "prj_docs")] {
        let world = World::new(4096, "2", ScalingMode::On);
        world.clock.advance(Duration::from_secs(45));
        for server in ["srv_own", "srv_two"] {
            let report =
                AgentReport { cpus: Some(2), takes_memory: true, ..AgentReport::new("0.5.0", Some(4096)) };
            block_on(world.servers.seen(&id(server), &world.team, &report, world.clock.now())).unwrap();
        }
        for (name, percent) in [("api", 60), ("docs", 30)] {
            world.serving(name, "srv_own", Some("c0ffee"));
            world.used(&ProjectId::parse(&format!("prj_{name}")).unwrap(), "srv_own", percent);
        }
        world.is_set_to("prj_api", 8192);
        if waits {
            world.deploy_waits("api");
        }
        assert!(world.tick().expect("it acts").why.starts_with("srv_own's apps used 90%"));
        assert_eq!(world.moves(), Some((goes.to_owned(), "srv_two".to_owned(), 512)), "waits: {waits}");
    }
}

#[test]
fn a_server_it_runs_on_is_not_drained_to_remove_it() {
    for waits in [false, true] {
        let world = World::roomy("2", ScalingMode::On);
        world.reports(&id("srv_own"), 4096);
        let made = world.made_and_called_in(3900).id;
        world.reports(&made, 3900);
        world.serving("api", made.as_str(), Some("c0ffee"));
        world.is_set_to("prj_api", 8192);
        if waits {
            world.deploy_waits("api");
        }
        world.looks_with(&["prj_api"]);
        let standing = if waits { Standing::Active } else { Standing::Draining };
        assert_eq!((world.standing(&made), world.moves().is_some()), (standing, !waits), "waits: {waits}");
    }
}
