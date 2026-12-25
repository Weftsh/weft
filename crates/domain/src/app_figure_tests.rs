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
    Say { deploy, made_at, memory_mb }
}

/// shop on srv_1, whose agent takes figures, with 512 set aside and `free_mb` left beside it. Nobody has the say.
fn shop(free_mb: u64) -> AppMemory {
    AppMemory {
        placed_on: server("srv_1"),
        aside_mb: 512,
        moving_to: None,
        say: None,
        takes_memory: true,
        free_mb: Some(free_mb),
    }
}

fn keeps(memory_mb: u64) -> Result<Handed, NotHanded> {
    Ok(Handed { memory_mb, write: None })
}

fn writes(memory_mb: u64, aside_mb: u64, by: u64) -> Result<Handed, NotHanded> {
    Ok(Handed { memory_mb, write: Some((aside_mb, say(by, memory_mb))) })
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
    let settled = |app: &AppMemory, live: u64| app.settled(&wants(live, 512).deploy);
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
