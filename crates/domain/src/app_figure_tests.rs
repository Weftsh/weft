//! Each line of the rule, in its order.

use super::*;
use crate::MemoryFigure;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

/// srv_1 asks for deploy `n` of shop's production, made at `n`, whose project says `memory_mb`.
fn wants(n: u64, memory_mb: u64) -> Wants {
    Wants {
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        deploy: RevisionId::parse(&format!("rev_{n}")).unwrap(),
        made_at: Timestamp::from_millis(n),
        figures: MemoryFigures {
            production: MemoryFigure::parse(&memory_mb.to_string()).unwrap(),
            ..MemoryFigures::default()
        },
    }
}

fn say(n: u64, memory_mb: u64) -> Say {
    let Wants { deploy, made_at, .. } = wants(n, 512);
    Say { deploy, made_at, memory_mb, own: true }
}

/// shop on srv_1, whose agent takes figures, with 512 set aside and `free_mb` left beside it. Nobody has the say.
fn shop(free_mb: u64) -> AppMemory {
    AppMemory {
        placed_on: server("srv_1"),
        aside_mb: 512,
        moving_to: None,
        booked_mb: None,
        say: None,
        takes_memory: true,
        free_mb: Some(free_mb),
    }
}

/// It moves to `to` for memory, where 2048 is booked for it.
fn for_memory(to: &str, app: AppMemory) -> AppMemory {
    AppMemory { moving_to: Some(server(to)), booked_mb: Some(2048), ..app }
}

/// As `hand` judges an app with no spread.
fn hand(wants: &Wants, app: Option<&AppMemory>) -> Result<Handed, NotHanded> {
    super::hand(wants, app, &[])
}

fn keeps(memory_mb: u64) -> Result<Handed, NotHanded> {
    Ok(Handed { memory_mb, write: None, spreads: Vec::new() })
}

fn writes(memory_mb: u64, aside_mb: u64, by: u64) -> Result<Handed, NotHanded> {
    Ok(Handed { memory_mb, write: Some((aside_mb, say(by, memory_mb))), spreads: Vec::new() })
}

#[test]
fn line_1_a_server_the_app_is_neither_on_nor_on_its_way_to_gets_nothing() {
    let elsewhere = AppMemory { placed_on: server("srv_2"), ..shop(4096) };
    assert_eq!(hand(&wants(1, 512), None), Err(NotHanded::NotThere));
    assert_eq!(hand(&wants(1, 512), Some(&elsewhere)), Err(NotHanded::NotThere));
    let past = AppMemory { moving_to: Some(server("srv_3")), ..elsewhere.clone() };
    assert_eq!(hand(&wants(1, 512), Some(&past)), Err(NotHanded::NotThere));
    let coming = AppMemory { moving_to: Some(server("srv_1")), ..elsewhere };
    assert_eq!(hand(&wants(1, 512), Some(&coming)), keeps(512));
}

#[test]
fn line_2_a_deploy_older_than_the_one_with_the_say_gets_what_is_set_aside() {
    let app = AppMemory { say: Some(say(6, 128)), ..shop(4096) };
    assert_eq!(hand(&wants(5, 2048), Some(&app)), keeps(512));
    let same_moment = Wants { deploy: RevisionId::parse("rev_other").unwrap(), ..wants(6, 2048) };
    let handed = hand(&same_moment, Some(&app)).unwrap();
    let (aside, by) = handed.write.expect("the one handed out later has the say");
    assert_eq!((aside, by.deploy.as_str(), by.memory_mb), (2048, "rev_other", 2048));
}

/// `AppMemoryMC.must-fail-booked.cfg`, its half about handing out.
#[test]
fn line_3_a_deploy_handed_out_while_a_move_holds_room_gets_what_is_set_aside() {
    let moving = AppMemory { moving_to: Some(server("srv_2")), ..shop(4096) };
    assert_eq!(hand(&wants(5, 2048), Some(&moving)), keeps(512));
    let decided = AppMemory { say: Some(say(4, 128)), ..moving };
    assert_eq!(hand(&wants(5, 2048), Some(&decided)), writes(512, 512, 5));
}

/// `AppMemoryMC.must-fail-handed.cfg`: no deploy is handed out, whatever it needs and whichever has the say.
#[test]
fn a_server_that_an_app_leaves_for_memory_gets_none_of_its_deploys() {
    let leaving = for_memory("srv_2", shop(688));
    for figure in [2048, 512, 128] {
        assert_eq!(hand(&wants(5, figure), Some(&leaving)), Err(NotHanded::Leaves), "{figure}");
    }
    let decided = AppMemory { say: Some(say(6, 128)), ..leaving };
    assert_eq!(hand(&wants(5, 512), Some(&decided)), Err(NotHanded::Leaves), "an older one neither");
    assert_eq!(
        decided.settled(&wants(6, 512).deploy, &[]),
        None,
        "nor is less set aside for one that goes live"
    );
}

/// Of an app with nothing routed, which the server that it leaves cannot give more.
#[test]
fn the_target_of_a_move_for_memory_gets_the_booked_figure_and_no_more_is_set_aside_where_the_app_is() {
    let coming = for_memory("srv_1", AppMemory { placed_on: server("srv_2"), ..shop(0) });
    assert_eq!(hand(&wants(5, 2048), Some(&coming)), writes(2048, 512, 5));
    assert_eq!(hand(&wants(5, 128), Some(&coming)), writes(2048, 512, 5), "whatever its project says since");
    let decided = AppMemory { say: Some(say(6, 128)), ..coming };
    assert_eq!(hand(&wants(5, 2048), Some(&decided)), keeps(2048), "an older one, which decides nothing");
}

#[test]
fn after_a_move_for_memory_a_deploy_is_handed_out_as_any() {
    let came = Say { own: false, ..say(4, 2048) };
    let switched = AppMemory { aside_mb: 2048, say: Some(came), ..shop(0) };
    assert_eq!(hand(&wants(5, 2048), Some(&switched)), writes(2048, 2048, 5));
    let left = AppMemory { placed_on: server("srv_2"), ..switched };
    assert_eq!(hand(&wants(5, 2048), Some(&left)), Err(NotHanded::NotThere));
}

#[test]
fn line_3_without_a_move_the_figure_is_what_the_app_needs_on_that_agent() {
    assert_eq!(hand(&wants(5, 2048), Some(&shop(4096))), writes(2048, 2048, 5));
    let older = AppMemory { takes_memory: false, ..shop(4096) };
    assert_eq!(hand(&wants(5, 2048), Some(&older)), keeps(512));
    let preview = Wants { environment: EnvTarget::Preview, ..wants(5, 2048) };
    assert_eq!(hand(&preview, Some(&shop(4096))), writes(256, 512, 5));
}

#[test]
fn line_4_more_than_the_server_has_room_for_is_refused_by_an_agent_that_takes_figures() {
    assert_eq!(hand(&wants(5, 2048), Some(&shop(1536))), writes(2048, 2048, 5));
    assert_eq!(hand(&wants(5, 2048), Some(&shop(1535))), Err(NotHanded::NoRoom { room_mb: 2047 }));
    assert_eq!(hand(&wants(5, 512), Some(&shop(0))), keeps(512));
    assert_eq!(hand(&wants(5, 128), Some(&shop(0))), writes(128, 512, 5));
    let unsaid = AppMemory { free_mb: None, ..shop(0) };
    assert_eq!(hand(&wants(5, 65_536), Some(&unsaid)), writes(65_536, 65_536, 5));
    let older = AppMemory { aside_mb: 128, takes_memory: false, ..shop(100) };
    assert_eq!(hand(&wants(5, 128), Some(&older)), writes(512, 512, 5));
}

#[test]
fn line_5_what_is_set_aside_already_is_written_only_once_a_deploy_has_the_say() {
    assert_eq!(hand(&wants(6, 512), Some(&shop(4096))), keeps(512));
    let decided = AppMemory { say: Some(say(5, 128)), ..shop(4096) };
    assert_eq!(hand(&wants(6, 512), Some(&decided)), writes(512, 512, 6));
}

/// The edge that the doc of `Say` and decision 0257 name.
#[test]
fn while_no_deploy_has_the_say_an_older_one_handed_out_again_takes_it() {
    assert_eq!(hand(&wants(6, 512), Some(&shop(4096))), keeps(512), "the newer one does not take it");
    assert_eq!(hand(&wants(5, 2048), Some(&shop(4096))), writes(2048, 2048, 5));
    assert_eq!(hand(&wants(5, 2048), Some(&shop(1000))), Err(NotHanded::NoRoom { room_mb: 1512 }));
}

/// `AppMemoryMC.must-fail-lower-first.cfg`.
#[test]
fn line_6_the_deploy_has_the_say_with_its_figure_and_never_less_is_set_aside() {
    assert_eq!(hand(&wants(5, 128), Some(&shop(4096))), writes(128, 512, 5));
    assert_eq!(hand(&wants(5, 1024), Some(&shop(4096))), writes(1024, 1024, 5));
    let again = AppMemory { say: Some(say(5, 128)), ..shop(4096) };
    assert_eq!(hand(&wants(5, 1024), Some(&again)), writes(1024, 1024, 5), "handed out again");
}

/// `Settle` in `specs/tla/AppMemory.tla`: `aside'` is the figure of the deploy with the say once that is the one live.
#[test]
fn the_deploy_with_the_say_sets_less_aside_once_it_is_live() {
    let app = AppMemory { say: Some(say(5, 128)), ..shop(0) };
    let settled =
        |app: &AppMemory, live: u64| app.settled(&wants(live, 512).deploy, &[]).map(|(aside_mb, _)| aside_mb);
    assert_eq!(settled(&app, 5), Some(128));
    assert_eq!((settled(&app, 4), settled(&app, 6)), (None, None), "`AppMemoryMC.must-fail-late.cfg`");
    let moving = AppMemory { moving_to: Some(server("srv_2")), ..app };
    assert_eq!(settled(&moving, 5), None, "`AppMemoryMC.must-fail-booked.cfg`, its half about going live");
    assert_eq!(settled(&shop(0), 5), None, "nobody has the say");
    let as_it_is = AppMemory { say: Some(say(5, 512)), ..shop(0) };
    assert_eq!(settled(&as_it_is, 5), None);
    let more = AppMemory { say: Some(say(5, 1024)), ..shop(4096) };
    assert_eq!(settled(&more, 5), None, "more is never set aside without a look for room");
}

/// `AppMemoryFailedMC.must-fail-unbooked.cfg`: the target built it with the 2048 booked there, and the move was cancelled.
#[test]
fn a_deploy_built_for_a_move_that_was_cancelled_sets_no_more_aside_than_the_app_has() {
    let app = AppMemory { say: Some(say(5, 2048)), ..shop(0) };
    let live = &wants(5, 2048).deploy;
    assert_eq!(app.settled(live, &[]), None);
    assert_eq!(app.settled(live, &[serving(4096, 0)]), Some((512, gets(2048))), "nor as a spread gets less");
}

/// shop's spread on srv_9 with `aside_mb`, whose agent takes figures, and `free_mb` left beside it.
fn serving(aside_mb: u64, free_mb: u64) -> SpreadMemory {
    SpreadMemory {
        server: server("srv_9"),
        serves: true,
        aside_mb,
        takes_memory: true,
        free_mb: Some(free_mb),
    }
}

fn gets(memory_mb: u64) -> Vec<SpreadStep> {
    vec![SpreadStep::Gets { server: server("srv_9"), memory_mb }]
}

fn ends(needs_mb: u64, room_mb: Option<u64>) -> Vec<SpreadStep> {
    vec![SpreadStep::Ends { server: server("srv_9"), served: true, needs_mb, room_mb }]
}

/// `Raised` in `specs/tla/SpreadMemory.tla`.
#[test]
fn a_spread_with_less_than_its_home_gets_that_or_ends() {
    let changes = |figure: u64, app: &AppMemory, spread: SpreadMemory| {
        super::hand(&wants(5, figure), Some(app), &[spread]).unwrap().spreads
    };
    let older = SpreadMemory { takes_memory: false, ..serving(512, 4096) };
    assert_eq!(changes(2048, &shop(4096), serving(512, 1536)), gets(2048));
    assert_eq!(changes(2048, &shop(4096), serving(512, 1535)), ends(2048, Some(2047)));
    assert_eq!(changes(2048, &shop(4096), SpreadMemory { free_mb: None, ..serving(512, 0) }), gets(2048));
    assert_eq!(changes(2048, &shop(4096), older.clone()), ends(2048, None));
    assert_eq!(changes(128, &shop(4096), serving(512, 0)), [], "`SpreadMemoryMC.must-fail-shrinks.cfg`");
    let small = AppMemory { aside_mb: 128, say: Some(say(4, 128)), ..shop(4096) };
    assert_eq!(changes(256, &small, older), [], "it has more already");
    assert_eq!(
        changes(128, &shop(0), serving(128, 1000)),
        gets(512),
        "what the home has, not the deploy's figure"
    );
    let moving = AppMemory { moving_to: Some(server("srv_2")), ..shop(4096) };
    assert_eq!(changes(2048, &moving, serving(128, 4096)), []);
}

/// A spread of it on an older agent has the default, and is owed that figure once the agent is updated.
#[test]
fn a_deploy_with_another_figure_than_the_default_has_the_say_also_where_it_is_set_aside() {
    let small = AppMemory { aside_mb: 128, ..shop(4096) };
    assert_eq!(hand(&wants(5, 128), Some(&small)), writes(128, 128, 5));
    let spread = super::hand(&wants(5, 512), Some(&shop(4096)), &[serving(2048, 0)]).unwrap();
    assert_eq!(
        spread.write,
        Some((512, say(5, 512))),
        "nor is the default left without it where a spread has more"
    );
}

/// `Lands`, and what sets the mark again (`SpreadMemoryMC.must-fail-forgets.cfg`).
#[test]
fn a_figure_that_came_with_a_server_is_not_the_deploys_own_until_one_is_handed_out() {
    let came = |memory_mb| Say { own: false, ..say(5, memory_mb) };
    assert_eq!(say(5, 2048).landed(2048, 512, true), came(512));
    assert_eq!(say(5, 128).landed(128, 512, false), came(512));
    assert_eq!(say(5, 128).landed(512, 512, false), came(512), "an older agent holds it to that");
    assert_eq!(say(5, 128).landed(512, 512, true), say(5, 128));
    assert_eq!(came(512).landed(512, 512, true), came(512));
    let app = AppMemory { say: Some(came(512)), ..shop(4096) };
    let own = |app: &AppMemory| hand(&wants(6, 512), Some(app)).unwrap().write.unwrap().1.own;
    assert!(own(&app));
    assert!(
        !own(&AppMemory { moving_to: Some(server("srv_2")), ..app }),
        "a move's figure is the one it has"
    );
}

/// `Settle` in `specs/tla/SpreadMemory.tla`.
#[test]
fn the_live_deploys_own_figure_is_that_of_each_spread_with_more() {
    let live = &wants(5, 512).deploy;
    let app = AppMemory { say: Some(say(5, 128)), ..shop(0) };
    assert_eq!(app.settled(live, &[serving(512, 0)]), Some((128, gets(128))));
    let set = AppMemory { aside_mb: 128, ..app };
    assert_eq!(
        set.settled(live, &[serving(512, 0)]),
        Some((128, gets(128))),
        "also where the home has it already"
    );
    let older = SpreadMemory { takes_memory: false, ..serving(512, 0) };
    assert_eq!(set.settled(live, &[older]), None, "it holds the app to 512");
    assert_eq!(set.settled(live, &[serving(64, 0)]), None, "never more");
    let came = AppMemory { say: Some(Say { own: false, ..say(5, 512) }), ..shop(0) };
    assert_eq!(came.settled(live, &[serving(2048, 0)]), None, "`SpreadMemoryMC.must-fail-landed.cfg`");
}
