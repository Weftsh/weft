//! The second report of a preview's smoke test, its picture: what waits for it, and what never does.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_testkit::time_that_ran::Limit;

use super::*;

/// Waits until `done`, ten seconds at most: whether it was.
fn soon(done: impl Fn() -> bool) -> bool {
    let limit = Limit::of(Duration::from_secs(10));
    while !done() && !limit.is_over() {
        std::thread::sleep(Duration::from_millis(10));
    }
    done()
}

#[test]
fn a_chrome_that_never_draws_holds_back_what_no_preview_answered() {
    let data = TempDir::new("agent-smoke-held");
    let (router, control_plane) = (StandIn::answering(200, "ok"), StandIn::answering(200, "{}"));
    let (clock, chrome) = (Arc::new(ManualClock::at(NOW_MS)), Chrome::default());
    let agent = &agent_with(&data, &router.url, &control_plane.url, &clock, Some(&chrome));
    let now = Timestamp::from_millis(NOW_MS);
    // The previews whose answer was told, without a picture nor a reason why there is none.
    let answered = || -> BTreeSet<String> {
        let reports = control_plane.reports().into_iter();
        let bare =
            reports.filter(|r| r["smoke"]["status"] == 200 && r["smoke"].as_object().unwrap().len() == 2);
        bare.map(|r| r["revision"].as_str().unwrap().to_owned()).collect()
    };
    let stop = &AtomicBool::new(false);
    let drawing = chrome.held.lock().unwrap();
    let (both, during, started) = std::thread::scope(|scope| {
        for revision in ["rev_1", "rev_2"] {
            later(data.path(), "prj_1", revision, now).unwrap();
        }
        route_all(&data, &[("rev_1", "preview"), ("rev_2", "preview")]);
        scope.spawn(move || agent.run_until(stop));
        let both = soon(|| answered().len() == 2);
        // And one routed while a picture is being taken.
        let taking = soon(|| !chrome.started.lock().unwrap().is_empty());
        later(data.path(), "prj_1", "rev_3", now).unwrap();
        route_all(&data, &[("rev_1", "preview"), ("rev_2", "preview"), ("rev_3", "preview")]);
        let during = taking && soon(|| answered().len() == 3);
        let started = chrome.started.lock().unwrap().len();
        drop(drawing);
        let pictured = soon(|| {
            control_plane.reports().iter().filter(|r| r["smoke"]["screenshot"].is_string()).count() == 3
        });
        stop.store(true, Ordering::SeqCst);
        (both, during && pictured, started)
    });
    assert!(both, "both were told while Chrome drew nothing: {:?}", control_plane.reports());
    assert!(during, "so was the third, and each picture came after: {:?}", control_plane.reports());
    assert_eq!(started, 1, "one picture at a time");
}

#[test]
fn a_picture_follows_what_the_preview_answered_in_order_whatever_stops_in_between() {
    let data = TempDir::new("agent-smoke-order");
    let router = StandIn::answering(200, "ok");
    let control_plane = StandIn::answering(503, r#"{"code":"unavailable","message":"restarting"}"#);
    let (clock, chrome) = (Arc::new(ManualClock::at(NOW_MS)), Chrome::default());
    let start = || agent_with(&data, &router.url, &control_plane.url, &clock, Some(&chrome));
    let agent = start();
    later(data.path(), "prj_1", "rev_1", Timestamp::from_millis(NOW_MS)).unwrap();
    route(&data, "preview");
    // No picture while the control plane has not taken the answer: its report could overtake that one.
    assert_eq!((agent.smoke_test_previews(), agent.photograph_previews()), (0, 0));
    assert!(chrome.started.lock().unwrap().is_empty());
    control_plane.answer(200, "{}");
    assert_eq!(agent.smoke_test_previews(), 1);
    assert!(noted(&data), "its picture is still to come");
    assert_eq!(agent.smoke_test_previews(), 0, "told once");
    // The agent is started again before the picture is taken, and the control plane is away once it is.
    drop(agent);
    let agent = start();
    control_plane.answer(503, r#"{"code":"unavailable","message":"restarting"}"#);
    assert_eq!((agent.smoke_test_previews(), agent.photograph_previews()), (0, 0));
    assert!(noted(&data), "kept, with its picture");
    control_plane.answer(200, "{}");
    assert_eq!((agent.smoke_test_previews(), agent.photograph_previews()), (0, 1));
    assert!(!noted(&data), "once told, it is done");
    assert_eq!((router.seen().len(), chrome.started.lock().unwrap().len()), (1, 1), "neither was done again");
    let told: Vec<(bool, bool)> = control_plane
        .reports()
        .iter()
        .map(|r| (r["smoke"]["status"] == 200, r["smoke"]["screenshot"].is_string()))
        .collect();
    assert_eq!(told, [(true, false), (true, false), (true, true), (true, true)]);
}

#[test]
fn a_note_an_agent_before_this_one_left_with_its_picture_is_told_and_done() {
    let data = TempDir::new("agent-smoke-older");
    let (router, control_plane) = (StandIn::answering(200, "ok"), StandIn::answering(200, "{}"));
    let (clock, chrome) = (Arc::new(ManualClock::at(NOW_MS)), Chrome::default());
    let agent = agent_with(&data, &router.url, &control_plane.url, &clock, Some(&chrome));
    let tested = json!({"status": 200, "millis": 4, "note": "no screenshot: Chrome took longer than 60 s"});
    let note = json!({"project": "prj_1", "revision": "rev_1", "built_at": NOW_MS, "tested": tested});
    std::fs::create_dir_all(data.path().join("smoke")).unwrap();
    std::fs::write(data.path().join("smoke/rev_1.json"), note.to_string()).unwrap();
    route(&data, "preview");
    assert_eq!((agent.smoke_test_previews(), agent.photograph_previews()), (1, 0));
    assert_eq!(control_plane.reports()[0]["smoke"], tested);
    assert!(!noted(&data) && router.seen().is_empty() && chrome.started.lock().unwrap().is_empty());
}
