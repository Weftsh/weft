//! The apps looked at again after a release: when, for how long, and what of them the agent's calls say.

use weft_testkit::time_that_ran::Limit;

use super::*;

/// What the next call says of its apps.
fn said(agent: &Agent) -> Option<Vec<String>> {
    let said = agent.client.hello().apps_silent?;
    assert_eq!(said.version.to_string(), VERSION);
    Some(said.projects.iter().cloned().map(Into::into).collect())
}

/// A server that took the release running now, with a note that `shop` and `blog` answered before, and has called in.
fn on_the_release(router: &Router, clock: &Arc<ManualClock>) -> (TempDir, Agent) {
    let data = TempDir::new("agent-after-release");
    std::fs::create_dir_all(data.path().join("releases")).unwrap();
    route(&data, &[("shop", "rev_1"), ("blog", "rev_1")]);
    // Written by the release before.
    let table = crate::last_routes(data.path()).unwrap();
    let now = weft_ports::Clock::now(&**clock).as_millis();
    write(&path(data.path()), &Note::before(VERSION, now, served(&table))).unwrap();
    let agent = agent(&data, router, clock);
    agent.answers.called_in(now);
    (data, agent)
}

/// Looks `times` times, a minute after each other.
fn look(agent: &Agent, clock: &Arc<ManualClock>, times: usize) {
    for _ in 0..times {
        agent.look_at_answers(&NOT_STOPPING);
        clock.advance(MINUTE);
    }
}

#[test]
fn says_in_every_call_which_apps_have_not_answered_for_ten_minutes_until_they_do() {
    let (router, clock) = (both(BROKEN, FINE), clock());
    let (data, agent) = on_the_release(&router, &clock);
    look(&agent, &clock, 10);
    assert_eq!(said(&agent), None, "nine minutes since the first look");
    look(&agent, &clock, 1);
    assert_eq!(said(&agent), Some(vec!["shop".to_owned()]));
    assert_eq!(said(&agent), Some(vec!["shop".to_owned()]), "in every call");
    // Deployed again since the last look.
    route(&data, &[("shop", "rev_2"), ("blog", "rev_1")]);
    assert_eq!(said(&agent), None);
    route(&data, &[("shop", "rev_1"), ("blog", "rev_1")]);
    router.now("shop.test", FINE);
    look(&agent, &clock, 1);
    assert_eq!(said(&agent), None, "it answers again");
}

#[test]
fn asks_once_a_minute_and_a_restart_begins_neither_the_hour_nor_the_ten_minutes_again() {
    let (router, clock) = (both(BROKEN, FINE), clock());
    let (data, first) = on_the_release(&router, &clock);
    look(&first, &clock, 5);
    drop(first);
    let second = agent(&data, &router, &clock);
    second.answers.called_in(weft_ports::Clock::now(&*clock).as_millis());
    look(&second, &clock, 6);
    assert_eq!(said(&second), Some(vec!["shop".to_owned()]));
    let third = agent(&data, &router, &clock);
    assert_eq!(said(&third), Some(vec!["shop".to_owned()]), "said from its first call on");
    router.asked();
    third.look_at_answers(&NOT_STOPPING);
    clock.advance(Duration::from_secs(59));
    third.look_at_answers(&NOT_STOPPING);
    assert_eq!(router.asked.lock().unwrap().len(), 2, "each app once in a minute");
    // Eleven minutes and 59 seconds have passed since its first call.
    clock.advance(Duration::from_secs(48 * 60));
    third.look_at_answers(&NOT_STOPPING);
    assert!(note(&data).is_some() && !router.asked().is_empty(), "a second before the hour is over");
    clock.advance(Duration::from_secs(1));
    third.look_at_answers(&NOT_STOPPING);
    assert_eq!((note(&data), router.asked().len(), said(&third)), (None, 0, None));
}

#[test]
fn an_app_asleep_moving_deployed_again_removed_private_or_stopped_for_the_disk_never_counts() {
    let mut moving = routed("shop", "rev_1");
    moving["moving"] = json!({"part": "leaving", "id": "mov_1"});
    let blog = routed("blog", "rev_1");
    let tables = [
        ("moving", json!({"routes": [moving, blog]})),
        ("deployed again", json!({"routes": [routed("shop", "rev_2"), blog]})),
        ("removed", json!({"routes": [blog]})),
        ("private", json!({"routes": [blog], "private": [routed("shop", "rev_1")]})),
    ];
    let sleeps = |router: &Router, _: &TempDir, _: &Agent| router.now("shop.test", Does::IsAsleep);
    let fills = |_: &Router, _: &TempDir, agent: &Agent| {
        agent.apps.stop_for_disk("shop/rev_1", "the disk is full").unwrap();
    };
    type Happens<'a> = Box<dyn Fn(&Router, &TempDir, &Agent) + 'a>;
    let mut cases: Vec<(&str, Happens<'_>)> = vec![("asleep", Box::new(sleeps)), ("filled", Box::new(fills))];
    for (what, table) in &tables {
        cases.push((what, Box::new(|_: &Router, data: &TempDir, _: &Agent| write_table(data, table))));
    }
    for (what, happens) in cases {
        let (router, clock) = (both(BROKEN, BROKEN), clock());
        let (data, agent) = on_the_release(&router, &clock);
        look(&agent, &clock, 5);
        happens(&router, &data, &agent);
        look(&agent, &clock, 1);
        assert_eq!(noted(&data, &["shop", "blog"]), ["blog"], "{what}");
        // Never again, whatever it does from here on.
        router.now("shop.test", BROKEN);
        route(&data, &[("shop", "rev_1"), ("blog", "rev_1")]);
        look(&agent, &clock, 5);
        assert_eq!(said(&agent), Some(vec!["blog".to_owned()]), "{what}");
    }
}

#[test]
fn a_server_with_no_note_asks_nothing_and_says_nothing() {
    let (router, clock) = (both(BROKEN, BROKEN), clock());
    let (data, agent) = on_the_release(&router, &clock);
    agent.answers.forget();
    agent.answers.called_in(1);
    look(&agent, &clock, 11);
    assert_eq!((note(&data), router.asked().len(), said(&agent)), (None, 0, None));
}

#[test]
fn a_look_under_way_never_writes_back_a_note_that_was_replaced_or_removed() {
    let next = Note::before(VERSION, 7, []);
    for replaced in [Some(next), None] {
        let (router, clock) = (both(BROKEN, FINE), clock());
        let (data, agent) = on_the_release(&router, &clock);
        let (path, meanwhile) = (path(data.path()), replaced.clone());
        *router.then.lock().unwrap() = Box::new(move || match &meanwhile {
            Some(next) => write(&path, next).unwrap(),
            None => drop(std::fs::remove_file(&path)),
        });
        look(&agent, &clock, 1);
        assert_eq!(router.asked().len(), 2);
        assert_eq!(note(&data), replaced);
    }
}

#[test]
fn a_router_that_never_answers_holds_up_no_claim_and_the_agent_leaves_all_the_same() {
    let (router, clock) = (both(Does::Hangs, Does::Hangs), clock());
    let (data, _) = on_the_release(&router, &clock);
    // As the release before left it: the apps are asked from the first claim answered here.
    let table = crate::last_routes(data.path()).unwrap();
    write(&path(data.path()), &Note::before(VERSION, 1, served(&table))).unwrap();
    let claims = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&claims);
    let table = std::fs::read_to_string(data.path().join("routes.json")).unwrap();
    let control_plane = crate::claimed::tests::answering(move |line, _| {
        if line.contains("/v1/agent/routes") {
            return (200, table.clone());
        }
        if line.contains("/v1/agent/claim") {
            counted.fetch_add(1, Ordering::SeqCst);
        }
        (200, "{}".to_owned())
    });
    let mut agent = crate::tests::started_on(&data, Arc::new(MemoryRuntime::default()), &control_plane)
        .with_clock(Arc::clone(&clock));
    agent.config.router.clone_from(&router.url);
    let (stop, limit) = (AtomicBool::new(false), Limit::of(Duration::from_secs(20)));
    std::thread::scope(|scope| {
        scope.spawn(|| agent.run_until(&stop).unwrap());
        while router.asked.lock().unwrap().is_empty() {
            assert!(!limit.is_over(), "the apps were never asked");
            std::thread::sleep(Duration::from_millis(5));
        }
        let (limit, before) = (Limit::of(ANSWER_LIMIT), claims.load(Ordering::SeqCst));
        while claims.load(Ordering::SeqCst) < before + 3 {
            // ast-grep-ignore: one-deadline-for-several-waits (for all three: that long are the apps asked)
            let over = limit.is_over();
            assert!(!over, "no claim while the apps are asked");
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::SeqCst);
    });
}
