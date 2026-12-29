use super::*;

const NOW: Timestamp = Timestamp::from_millis(1_796_580_000_000);

fn app(awake: Awake, idle_minutes: u64, freeze_after_minutes: Option<u64>) -> ServerApp {
    ServerApp {
        project: ProjectId::parse("prj_shop").unwrap(),
        revision: "rev_1".to_owned(),
        awake,
        last_visit: Some(NOW.minus(Duration::from_secs(idle_minutes * 60))),
        freeze_after: freeze_after_minutes.map(|minutes| Duration::from_secs(minutes * 60)),
        stands_in_for: None,
        over_memory: None,
    }
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

#[test]
fn an_app_that_may_freeze_is_idle_once_nobody_has_opened_it_for_a_minute() {
    assert_eq!(app(Awake::Running, 0, Some(15)).state(NOW), AppState::Running);
    assert_eq!(app(Awake::Running, 1, Some(15)).state(NOW), AppState::Idle);
    assert_eq!(app(Awake::Running, 10, Some(15)).freezes_in(NOW), Some(Duration::from_secs(5 * 60)));
}

#[test]
fn an_app_that_never_freezes_runs_however_long_nobody_opens_it() {
    let production = app(Awake::Running, 120, None);
    assert_eq!(production.state(NOW), AppState::Running);
    assert_eq!(production.freezes_in(NOW), None);
}

#[test]
fn an_app_its_router_has_not_seen_is_running() {
    let unseen = ServerApp { last_visit: None, ..app(Awake::Running, 0, Some(15)) };
    assert_eq!(unseen.state(NOW), AppState::Running);
}

#[test]
fn an_idle_app_past_its_time_freezes_in_nothing_until_its_router_freezes_it() {
    assert_eq!(app(Awake::Running, 16, Some(15)).freezes_in(NOW), Some(Duration::ZERO));
}

#[test]
fn a_frozen_or_waking_app_says_so_and_is_never_idle() {
    assert_eq!(app(Awake::Frozen, 40, Some(15)).state(NOW), AppState::Frozen);
    assert_eq!(app(Awake::Waking, 40, Some(15)).state(NOW), AppState::Waking);
    assert_eq!(app(Awake::Frozen, 40, Some(15)).freezes_in(NOW), None);
}

#[test]
fn reads_what_it_writes_and_takes_idle_as_running() {
    for awake in [Awake::Stopped, Awake::Frozen, Awake::Waking, Awake::Running] {
        assert_eq!(Awake::parse(awake.as_str()), Some(awake));
    }
    assert_eq!(Awake::parse("idle"), Some(Awake::Running));
    assert_eq!(Awake::parse("asleep"), None);
}

#[test]
fn counts_a_servers_apps_by_their_state_now() {
    let said = ServerApps {
        server: server("srv_1"),
        at: NOW,
        apps: vec![
            app(Awake::Running, 0, None),
            app(Awake::Running, 5, Some(15)),
            app(Awake::Frozen, 30, Some(15)),
            app(Awake::Frozen, 60, Some(15)),
            app(Awake::Stopped, 60, Some(15)),
        ],
        tls: crate::ServerTls::default(),
    };
    assert_eq!(said.counts(NOW), StateCounts { running: 1, idle: 1, frozen: 2, waking: 0, stopped: 1 });
}

#[test]
fn an_app_its_server_stopped_for_filling_its_disk_has_failed_and_says_why() {
    let stopped = app(Awake::Stopped, 120, Some(15));
    assert_eq!(stopped.state(NOW), AppState::Failed);
    assert_eq!((stopped.idle_for(NOW), stopped.freezes_in(NOW)), (None, None));
    assert!(stopped.why().is_some_and(|why| why.contains("disk") && why.contains("Deploy it again")));
    assert_eq!(app(Awake::Running, 0, None).why(), None);
    assert_eq!(app(Awake::Frozen, 0, None).why(), None);
}

#[test]
fn of_two_servers_words_on_one_deployment_takes_the_more_awake() {
    let (a, b) = (server("srv_a"), server("srv_b"));
    let (left, running) = (app(Awake::Frozen, 3, Some(15)), app(Awake::Running, 0, Some(15)));
    let words = [(&a, &left), (&b, &running)];
    assert_eq!(most_awake(words).map(|(id, _)| id), Some(&b));
    let words = [(&b, &running), (&a, &left)];
    assert_eq!(most_awake(words).map(|(id, _)| id), Some(&b));
    assert_eq!(most_awake([]), None);
}

#[test]
fn counts_the_room_left_by_what_placement_sets_aside() {
    let room = |free_mb, productions, previews| Room { free_mb, productions, previews };
    assert_eq!(Room::left(2048, 256), room(1792, 3, 7));
    assert_eq!(Room::left(2048, 768), room(1280, 2, 5));
    assert_eq!(Room::left(2048, 1792), room(256, 0, 1), "a project's previews still fit");
    assert_eq!(Room::left(2048, 1793), room(255, 0, 0));
    assert_eq!(Room::left(512, 768), room(0, 0, 0), "more set aside than it has");
}

#[test]
fn why_a_build_failed_is_held_to_a_line_of_what_the_command_said_last() {
    let held = |why: &str| StandsInFor::held(why).to_string();
    assert_eq!(
        held("`npm ci` exited with 1:\n\nnpm ERR! code E404\nnpm ERR! no such package\n"),
        "`npm ci` exited with 1: npm ERR! no such package"
    );
    assert_eq!(held("\n  no space left on the server\nmore of it"), "no space left on the server");
    assert_eq!(
        (held("`npm ci` exited with 1:"), held(" \n")),
        ("`npm ci` exited with 1".to_owned(), "its build failed".to_owned())
    );
}
