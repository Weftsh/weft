//! A deploy whose app runs on a server with too little memory for it says so, and only then (decision 0257).

use weft_domain::{
    AppSay, Handed, MemoryFigure, MemoryFigures, MoveCause, MoveId, MovePhase, NotHanded, Wants,
};
use weft_ports::{FigureStore, ServerStoreError};

use super::*;

/// `srv_1` runs three apps of 512 MB: this is what it has with 688 beside them, so room for 1200 of one.
const WITH_688_FREE: Option<u64> = Some(3 * 512 + 688);
const SHORT: &str = "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB: lower its memory, or make room there";
const PREVIEWS_SHORT: &str = "shop's previews need 2048 MB, and srv_1, where they run, has room for 1200 MB: lower \
                              their memory, or make room there";

/// A store that nobody may ask.
struct Unasked;

impl FigureStore for Unasked {
    async fn hand_memory(
        &self,
        _: &Wants,
        _: weft_ports::WordOfSpread<'_>,
    ) -> Result<Result<Handed, NotHanded>, ServerStoreError> {
        panic!("a list hands nothing out")
    }
    async fn settle_memory(
        &self,
        _: &ProjectId,
        _: weft_domain::EnvTarget,
        _: &weft_domain::RevisionId,
    ) -> Result<bool, ServerStoreError> {
        panic!("a list sets nothing aside")
    }
    async fn figures_owed(&self) -> Result<Vec<AppSay>, ServerStoreError> {
        panic!("a list sets nothing aside")
    }
    async fn says_of(&self, _: &[ProjectId]) -> Result<Vec<AppSay>, ServerStoreError> {
        panic!("who has the say is read though no deploy would wait for memory")
    }
}

/// The team's projects, shop saying `figure` for its production and its previews.
fn ours(figure: &str) -> Vec<Project> {
    let figure = MemoryFigure::parse(figure).unwrap();
    let memory = MemoryFigures { production: figure, previews: figure };
    let shop = Project { memory, ..project("shop") };
    vec![shop, project("blog"), project("docs")]
}

/// The team of `World::new`, whose `srv_1` has `memory_mb` and an agent that takes figures, or does not.
fn world(memory_mb: Option<u64>, takes_memory: bool) -> World {
    let world = World::new();
    let report = AgentReport { takes_memory, ..AgentReport::new("0.1.0", memory_mb) };
    block_on(world.servers.seen(&server("srv_1"), &TeamId::first(), &report, world.clock.now())).unwrap();
    world
}

/// Where the deploys go while shop says `figure`, as a list of them reads it.
fn listed(world: &World, figure: &str, says: &impl FigureStore) -> (WhereTo, Queue) {
    let to = block_on(world.builds().where_to(&TeamId::first(), &ours(figure))).unwrap();
    let queue = block_on(world.queue());
    (block_on(to.deciding(&queue, says)).unwrap(), queue)
}

fn waits(world: &World, figure: &str, deploy: &Revision) -> Option<String> {
    let (to, queue) = listed(world, figure, &world.servers);
    assert_eq!(to.nowhere_for(deploy), None, "it has a server");
    to.no_room_for(&queue, deploy).map(|why| why.to_string())
}

fn dry_run(world: &World, figure: &str, branch: &str) -> Result<ServerId, String> {
    let ours = ours(figure);
    let plan = block_on(world.builds().plan(&ours[0], branch, None, &ours)).unwrap();
    plan.server.map_err(|why| why.to_string())
}

/// What the store says as `srv_1` is handed `deploy` while shop says `figure`.
fn handed(world: &World, figure: &str, deploy: &Revision) -> Result<u64, NotHanded> {
    let queue = block_on(world.queue());
    let wants = Wants {
        project: deploy.project.clone(),
        environment: deploy.environment,
        server: server("srv_1"),
        deploy: deploy.id.clone(),
        made_at: queue.waiting_for(&deploy.id).unwrap().created_at,
        figures: ours(figure)[0].memory,
    };
    block_on(world.servers.hand_memory(&wants, &|_| None)).unwrap().map(|handed| handed.memory_mb)
}

/// A drain takes shop's production from `srv_1` to `srv_2`, where it holds what the app has.
fn drains_shop(world: &World) {
    moves_shop(world, MoveCause::Drain, 512);
}

/// Shop's production moves from `srv_1` to `srv_2`, where `memory_mb` is held for it.
fn moves_shop(world: &World, cause: MoveCause, memory_mb: u64) {
    world.says("srv_2", EVERY, X86);
    let report = AgentReport { takes_memory: true, ..AgentReport::new("0.1.0", Some(4096)) };
    block_on(world.servers.seen(&server("srv_2"), &TeamId::first(), &report, world.clock.now())).unwrap();
    let now = world.clock.now();
    let booking = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: project("shop").id,
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server("srv_2"),
        memory_mb,
        phase: MovePhase::Booked,
        cause,
        booked_at: now,
        changed_at: now,
        names_at: None,
        led_at: None,
        why: None,
    };
    assert!(block_on(world.servers.book(booking)).unwrap());
}

#[test]
fn a_deploy_its_apps_server_has_no_memory_for_says_so_as_a_dry_run_does() {
    let world = world(WITH_688_FREE, true);
    assert_eq!(dry_run(&world, "2048", "main"), Err(SHORT.to_owned()));
    let shop = world.deploy("shop");
    assert_eq!(waits(&world, "2048", &shop).as_deref(), Some(SHORT));
}

#[test]
fn a_preview_its_apps_server_has_no_memory_for_says_so_of_the_previews() {
    let world = world(Some(3 * 512 + 256 + 944), true);
    let previews = Placement {
        project: project("shop").id,
        environment: EnvTarget::Preview,
        server: server("srv_1"),
        memory_mb: 256,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(previews)).unwrap();
    assert_eq!(dry_run(&world, "2048", "feature"), Err(PREVIEWS_SHORT.to_owned()));
    let (preview, _) = block_on(world.builds().deploy(&project("shop"), "feature", None)).unwrap();
    assert_eq!(waits(&world, "2048", &preview).as_deref(), Some(PREVIEWS_SHORT));
}

/// What is said and what the store does as it hands the deploy out are one rule: every case is taken through both.
#[test]
fn a_deploy_says_it_waits_for_memory_exactly_where_the_store_refuses_it() {
    let nothing = |_: &World| {};
    let says_128_since = |world: &World| {
        let newer = world.deploy("shop");
        assert_eq!(handed(world, "128", &newer), Ok(128));
    };
    /// Its name, `srv_1`'s memory and whether its agent takes figures, shop's figure, what happens first, and what the
    /// deploy is handed, or else the room there is.
    type Case<'a> = (&'a str, Option<u64>, bool, &'a str, &'a dyn Fn(&World), Result<u64, u64>);
    let cases: [Case; 10] = [
        ("more than there is", WITH_688_FREE, true, "2048", &nothing, Err(1200)),
        ("one more than fits", WITH_688_FREE, true, "1201", &nothing, Err(1200)),
        ("it just fits", WITH_688_FREE, true, "1200", &nothing, Ok(1200)),
        ("the same, with nothing free", Some(3 * 512), true, "512", &nothing, Ok(512)),
        ("less, with nothing free", Some(3 * 512), true, "128", &nothing, Ok(128)),
        ("more, with nothing free", Some(3 * 512), true, "513", &nothing, Err(512)),
        ("a move holds room", WITH_688_FREE, true, "2048", &drains_shop, Ok(512)),
        ("an agent that takes no figures", WITH_688_FREE, false, "2048", &nothing, Ok(512)),
        ("a server that never said its memory", None, true, "2048", &nothing, Ok(2048)),
        ("a newer deploy has the say", WITH_688_FREE, true, "2048", &says_128_since, Ok(512)),
    ];
    for (case, memory_mb, takes_memory, figure, before, expected) in cases {
        let world = world(memory_mb, takes_memory);
        let shop = world.deploy("shop");
        before(&world);
        let short = |room_mb| SHORT.replace("2048", figure).replace("1200", &format!("{room_mb}"));
        assert_eq!(waits(&world, figure, &shop), expected.err().map(short), "{case}");
        let refused = |room_mb| NotHanded::NoRoom { room_mb };
        assert_eq!(handed(&world, figure, &shop), expected.map_err(refused), "{case}");
    }
}

/// It is refused for the move then, and its server is as short as it was before.
#[test]
fn a_deploy_whose_app_moves_for_memory_says_what_it_says_without_a_move() {
    let world = world(WITH_688_FREE, true);
    let shop = world.deploy("shop");
    let without = ["2048", "1200"].map(|figure| waits(&world, figure, &shop));
    assert_eq!(without, [Some(SHORT.to_owned()), None]);
    moves_shop(&world, MoveCause::Memory, 2048);
    assert_eq!(["2048", "1200"].map(|figure| waits(&world, figure, &shop)), without);
    assert_eq!(["2048", "1200"].map(|figure| handed(&world, figure, &shop)), [Err(NotHanded::Leaves); 2]);
}

#[test]
fn a_deploy_that_was_handed_out_waits_for_no_memory_whatever_its_project_says_since() {
    let world = world(WITH_688_FREE, true);
    let shop = world.deploy("shop");
    let job = world.asks("srv_1").unwrap();
    assert_eq!(waits(&world, "2048", &shop), None, "srv_1 builds it");
    world.reports(&job, "srv_1", BuildEnd::Ready);
    assert_eq!(waits(&world, "2048", &shop), None, "it is live");
}

#[test]
fn who_has_the_say_is_read_only_when_a_deploy_would_else_wait_for_memory() {
    let world = world(WITH_688_FREE, true);
    listed(&world, "2048", &Unasked);
    let shop = world.deploy("shop");
    let (to, queue) = listed(&world, "1200", &Unasked);
    assert_eq!(to.no_room_for(&queue, &shop), None);
}

#[test]
fn a_deploy_that_waits_for_memory_is_no_build_before_another() {
    let world = world(WITH_688_FREE, true);
    world.builds_a("srv_1", "blog");
    world.deploy("shop");
    let docs = world.deploy("docs");
    let before = |figure: &str| {
        let (to, queue) = listed(&world, figure, &world.servers);
        to.behind(&queue, &[&docs]).remove(&docs.id).unwrap().before
    };
    assert_eq!(before("1200"), 1, "shop's comes first");
    assert_eq!(before("2048"), 0, "srv_1 passes over shop's");
}
