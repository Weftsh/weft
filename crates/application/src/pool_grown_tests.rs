//! Apps that have grown out of their servers, as the pool counts them: which of them a new server is added for, and what
//! the pool holds for one that has a server to go to.

use weft_domain::autoscale::decide;
use weft_domain::{
    Arch, CustomDomain, Move, MoveCause, MoveId, MovePhase, PoolServer, Scaling, ScalingPolicy,
};

use super::*;
use crate::moving_for_memory::{StillShort, move_for_memory};
use crate::pool_grown::Grown;

/// What a look has read, and the list it was handed.
struct Look {
    records: Vec<ServerRecord>,
    made: Vec<CloudServer>,
    whereabouts: Whereabouts,
    jobs: Vec<Job>,
    projects: Vec<Project>,
    list: Vec<StillShort>,
    new_server_mb: Option<u64>,
}

/// A server whose agent takes figures.
fn newer(id: &str, memory_mb: u64) -> ServerRecord {
    ServerRecord { takes_memory: true, ..record(id, memory_mb, &["prod", "preview"], 0) }
}

/// shop's production has 512 of the 1024 MB of srv_a, the team's own, and a deploy of it waits for the 2048 its project
/// says now. The last turn of the moves loop found no server for it.
fn grown() -> Look {
    let shop = shop_on("srv_a", 512);
    Look {
        records: vec![newer("srv_a", 1024)],
        made: Vec::new(),
        whereabouts: Whereabouts { placements: vec![shop.clone()], ..Whereabouts::default() },
        jobs: vec![deploy("shop", EnvTarget::Production, "rev_1")],
        projects: vec![project_with("shop", "2048")],
        list: vec![StillShort { placed: shop, cancelled: Vec::new() }],
        new_server_mb: None,
    }
}

/// shop's move from srv_a to `to`.
fn shops_move(to: &str, phase: MovePhase) -> Move {
    let (id, to) = (MoveId::parse("mov_1").unwrap(), (ServerId::parse(to).unwrap(), 2048));
    Move { phase, ..move_for_memory(id, &TeamId::first(), &shop_on("srv_a", 512), to, NOW) }
}

impl Look {
    fn pool(&self) -> Pool {
        let grown = Some(Grown { apps: &self.list, arch: Arch::X86_64 });
        let (jobs, projects, new_server_mb) = (&*self.jobs, &*self.projects, self.new_server_mb);
        let waiting = Waiting { jobs, projects, grown, new_server_mb, ..Waiting::default() };
        pool_of(LIMIT, &self.made, &self.records, &self.whereabouts, None, waiting, NOW)
    }

    /// A server Weft made has called in with `memory_mb`.
    fn joined_by(&mut self, id: &str, memory_mb: u64) {
        self.records.push(newer(id, memory_mb));
        self.made.push(CloudServer {
            id: ServerId::parse(id).unwrap(),
            team: TeamId::first(),
            kind: CloudKind::Hetzner,
            machine: weft_domain::MachineId::parse("1").ok(),
            region: "fsn1".to_owned(),
            created_at: Timestamp::from_millis(0),
            size: None,
            price: None,
        });
    }

    /// blog's production, which grew to 2048 MB as well, runs on `server`.
    fn blog_grew_on(&mut self, server: &str) {
        let blog = Placement { project: ProjectId::parse("blog").unwrap(), ..shop_on(server, 512) };
        self.whereabouts.placements.push(blog.clone());
        self.jobs.push(deploy("blog", EnvTarget::Production, "rev_2"));
        self.projects.push(project_with("blog", "2048"));
        self.list.push(StillShort { placed: blog, cancelled: Vec::new() });
    }
}

fn server<'a>(pool: &'a Pool, id: &str) -> &'a PoolServer {
    pool.servers.iter().find(|s| s.id.as_str() == id).unwrap()
}

/// Long after the last thing the autoscaler did.
fn decided(pool: &Pool) -> Scaling {
    decide(&ScalingPolicy::default(), pool, None, NOW)
}

#[test]
fn an_app_that_a_new_server_helps_waits_with_its_whole_figure() {
    let look = grown();
    assert_eq!((look.pool().waiting_mb, decided(&look.pool())), (2048, Scaling::ScaleOut));
}

#[test]
fn it_waits_only_where_a_new_server_would_hold_that_figure() {
    for (new_server_mb, waiting_mb) in [(Some(2047), 0), (Some(2048), 2048), (Some(3900), 2048), (None, 2048)]
    {
        let look = Look { new_server_mb, ..grown() };
        assert_eq!(look.pool().waiting_mb, waiting_mb, "{new_server_mb:?}");
    }
}

#[test]
fn no_second_server_is_added_once_one_with_room_has_called_in_since_the_list_was_made() {
    let mut look = grown();
    look.joined_by("srv_new", 3900);
    let pool = look.pool();
    assert_eq!(pool.waiting_mb, 0);
    assert!(!matches!(decided(&pool), Scaling::ScaleOut), "{:?}", decided(&pool));
}

/// What a booked move holds, and what it keeps the look from, before the loop has booked it.
#[test]
fn the_server_it_goes_to_is_kept_for_it_until_its_move_is_booked() {
    let mut look = grown();
    look.joined_by("srv_new", 16384);
    let pool = look.pool();
    let new = server(&pool, "srv_new");
    assert_eq!((new.memory_reserved_mb, new.apps, new.movable), (2048, 0, false));
    assert_eq!(pool.under_way, [MoveCause::Memory], "nothing is evened out onto it");
    assert!(matches!(decided(&pool), Scaling::Hold(_)), "{:?}", decided(&pool));
    // The same pool with nothing on the list is what drains the server Weft just made.
    look.list.clear();
    assert_eq!(decided(&look.pool()), Scaling::Drain(ServerId::parse("srv_new").unwrap()));
}

/// A new app that would have had the last of its room waits for a server of its own.
#[test]
fn a_new_app_does_not_count_on_the_room_held_for_it() {
    let mut look = grown();
    look.records = vec![newer("srv_a", 600)];
    look.joined_by("srv_new", 2100);
    look.jobs.extend(new_productions(1));
    assert_eq!(look.pool().waiting_mb, 512);
    look.list.clear();
    assert_eq!(look.pool().waiting_mb, 0);
}

/// A server takes part in one move at a time. What the first leaves may be room enough for the second, so no server is
/// added for that one before the first has gone.
#[test]
fn of_two_on_one_server_the_second_waits_until_the_first_has_gone() {
    let mut look = grown();
    look.records = vec![newer("srv_a", 2048)];
    look.blog_grew_on("srv_a");
    assert_eq!(look.pool().waiting_mb, 4096, "neither has a server to go to");
    look.joined_by("srv_new", 3900);
    let pool = look.pool();
    assert_eq!((pool.waiting_mb, server(&pool, "srv_new").memory_reserved_mb), (0, 2048));
}

/// Two servers' apps want the room of one: the first has it, and the other waits for another server.
#[test]
fn of_two_that_want_the_same_room_one_has_it_and_the_other_waits() {
    let mut look = grown();
    look.records.push(newer("srv_b", 1024));
    look.blog_grew_on("srv_b");
    look.joined_by("srv_new", 3900);
    let pool = look.pool();
    assert_eq!((pool.waiting_mb, server(&pool, "srv_new").memory_reserved_mb), (2048, 2048));
}

/// What has come about since the list was made, or keeps the app whatever server is added.
#[test]
fn an_app_that_waits_no_more_or_that_no_server_helps_is_not_counted() {
    type Since = (&'static str, fn(&mut Look));
    let since: [Since; 10] = [
        ("it is on another server than the list has it", |look| {
            look.records.push(newer("srv_b", 1024));
            look.whereabouts.placements = vec![shop_on("srv_b", 512)];
        }),
        ("a move of it is under way", |look| {
            look.records.push(newer("srv_b", 2048));
            look.whereabouts.moving = vec![shops_move("srv_b", MovePhase::Booked)];
        }),
        ("no deploy waits", |look| look.jobs.clear()),
        ("the deploy that waits is another app's", |look| {
            look.jobs = vec![deploy("shop", EnvTarget::Preview, "rev_1")];
        }),
        ("what waits is no deploy", |look| {
            let JobKind::Build { ahead, .. } = &mut look.jobs[0].kind else { panic!("not a build") };
            *ahead = true;
        }),
        ("its figure was lowered to what fits", |look| look.projects = vec![project_with("shop", "1024")]),
        ("room was made on its server", |look| look.records = vec![newer("srv_a", 2048)]),
        ("its server calls in no more, which is the failover's to mend", |look| {
            look.records[0].last_seen = Timestamp::from_millis(NOW.as_millis() - 60_000);
        }),
        ("a domain holds it there since", |look| {
            let apex = CustomDomain::parse("shop.example", &[]).unwrap();
            look.whereabouts.pinned.insert(ProjectId::parse("shop").unwrap(), vec![apex]);
        }),
        ("a move of it was cancelled for this deploy", |look| {
            look.list[0].cancelled = vec![shops_move("srv_gone", MovePhase::Cancelled)];
        }),
    ];
    for (case, comes_about) in since {
        let mut look = grown();
        assert_eq!(look.pool().waiting_mb, 2048, "not yet {case}");
        comes_about(&mut look);
        let pool = look.pool();
        assert_eq!(pool.waiting_mb, 0, "{case}");
        let booked = look.whereabouts.moving.len();
        assert_eq!(pool.under_way.len(), booked, "nothing is held for it: {case}");
    }
}

/// Its build is on its server alone, so no other server could run it.
#[test]
fn an_app_with_its_only_build_on_its_server_is_not_counted() {
    let mut look = grown();
    look.whereabouts.only_builds.insert((ProjectId::parse("shop").unwrap(), EnvTarget::Production));
    assert_eq!(look.pool().waiting_mb, 0);
}

/// The servers Weft makes have x86 processors.
#[test]
fn an_app_known_to_run_on_another_kind_of_processor_is_not_counted() {
    for (arch, waiting_mb) in [(Arch::Aarch64, 0), (Arch::X86_64, 2048)] {
        let mut look = grown();
        look.records[0].arch = Some(arch);
        assert_eq!(look.pool().waiting_mb, waiting_mb, "{arch:?}");
    }
}

/// `grown`, where a new server would have too little for shop's 2048 MB, and srv_big, which Weft made, has them. It is
/// being drained, and still runs docs.
fn only_a_drained_one_has_room() -> Look {
    let mut look = Look { new_server_mb: Some(1800), ..grown() };
    look.joined_by("srv_big", 512 + 2048);
    look.records[1].standing = Standing::Draining;
    let docs = Placement { project: ProjectId::parse("docs").unwrap(), ..shop_on("srv_big", 512) };
    look.whereabouts.placements.push(docs);
    look
}

/// It is kept, and then the app has a server to go to.
#[test]
fn a_server_being_drained_is_kept_for_an_app_that_only_it_would_help() {
    let mut look = only_a_drained_one_has_room();
    let big = ServerId::parse("srv_big").unwrap();
    assert_eq!((look.pool().waiting_mb, decided(&look.pool())), (2048, Scaling::Undrain(big)));
    look.records[1].standing = Standing::Active;
    let pool = look.pool();
    assert_eq!((pool.waiting_mb, server(&pool, "srv_big").memory_reserved_mb), (0, 512 + 2048));
}

/// One with a lower id that is being drained too has too little for it.
#[test]
fn of_two_servers_being_drained_the_one_that_would_help_the_app_is_kept() {
    let mut look = only_a_drained_one_has_room();
    look.joined_by("srv_a_small", 512 + 100);
    let small = look.records.len() - 1;
    look.records[small].standing = Standing::Draining;
    let blog = Placement { project: ProjectId::parse("blog").unwrap(), ..shop_on("srv_a_small", 512) };
    look.whereabouts.placements.push(blog);
    let big = ServerId::parse("srv_big").unwrap();
    assert_eq!((look.pool().waiting_mb, decided(&look.pool())), (2048, Scaling::Undrain(big)));
}

/// A server the team has still takes it where another cancelled a move of it (decision 1679), and so does this one.
#[test]
fn it_is_kept_after_another_server_cancelled_a_move_of_the_app_and_not_after_it_did_itself() {
    for (cancelled_by, waiting_mb) in [("srv_gone", 2048), ("srv_big", 0)] {
        let mut look = only_a_drained_one_has_room();
        look.list[0].cancelled = vec![shops_move(cancelled_by, MovePhase::Cancelled)];
        assert_eq!(look.pool().waiting_mb, waiting_mb, "{cancelled_by}");
    }
}

#[test]
fn it_is_not_kept_where_the_app_could_not_go_there() {
    type Differs = (&'static str, fn(&mut Look));
    let differs: [Differs; 5] = [
        ("Weft did not make it", |look| look.made.clear()),
        ("one megabyte too little is free", |look| look.records[1].memory_mb = Some(512 + 2047)),
        ("its agent does not take figures", |look| look.records[1].takes_memory = false),
        ("it runs a spread of the app", |look| {
            look.records[1].memory_mb = Some(8192);
            look.whereabouts.spreads = vec![shop_spread("srv_big", 512, SpreadPhase::Serving)];
        }),
        ("the app is on it, and leaves with the drain", |look| {
            look.records[1].memory_mb = Some(8192);
            look.whereabouts.placements = vec![shop_on("srv_big", 512)];
            look.list[0].placed = shop_on("srv_big", 512);
        }),
    ];
    for (case, change) in differs {
        let mut look = only_a_drained_one_has_room();
        change(&mut look);
        assert_eq!(look.pool().waiting_mb, 0, "{case}");
    }
}

#[test]
fn of_two_that_only_it_would_help_one_is_counted_where_it_has_room_for_one() {
    let mut look = only_a_drained_one_has_room();
    look.records.push(newer("srv_b", 1024));
    look.blog_grew_on("srv_b");
    assert_eq!(look.pool().waiting_mb, 2048);
}
