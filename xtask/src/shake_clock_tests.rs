use std::cell::Cell;

use super::together::tests::{has_all, program};
use super::*;
use crate::own_tree::whole;
use crate::temp_folder::TempFolder;

const LONG: Duration = Duration::from_secs(120);
/// Far more than `LIMIT` below, which no busy machine takes: these are red for the jump and for nothing else.
const AN_HOUR: Duration = Duration::from_secs(3600);

/// #2293's test, with a limit no machine is held up for, and as it was mended. `waits_under_a_longer_limit` is sound: the
/// clock is an hour later once, not at each of its waits.
const TOY: &str = r#"
    use std::time::{Duration, Instant};
    const LIMIT: Duration = Duration::from_secs(1800);
    fn tries(mut again: impl FnMut() -> bool) -> usize {
        let mut tries = 1;
        while tries < 5 && again() { tries += 1; }
        tries
    }
    #[test] fn has_a_limit() {
        let deadline = Instant::now() + LIMIT;
        assert_eq!(tries(|| Instant::now() < deadline), 5, "it gave up");
    }
    #[test] fn holds_its_clock() {
        let mut left = 4;
        assert_eq!(tries(|| { left -= 1; left >= 0 }), 5);
    }
    #[test] fn waits_under_a_longer_limit() {
        let (_kept, never) = std::sync::mpsc::channel::<()>();
        let (lock, told) = (std::sync::Mutex::new(()), std::sync::Condvar::new());
        let (deadline, wait) = (Instant::now() + LIMIT * 4, Duration::from_millis(5));
        let again = || {
            std::thread::park_timeout(wait);
            assert!(never.recv_timeout(wait).is_err());
            drop(told.wait_timeout(lock.lock().unwrap(), wait).unwrap());
            Instant::now() < deadline
        };
        assert_eq!(tries(again), 5, "its waits took longer than they were given");
    }
    #[test] fn starts_a_program() {
        let maps = std::process::Command::new("cat").arg("/proc/self/maps").output().unwrap();
        assert!(maps.status.success());
        assert!(!String::from_utf8_lossy(&maps.stdout).contains("/clock.so"), "its clock is not the real one");
    }
    #[test] fn fails_anyway() { panic!("always"); }
"#;

/// Whether this is a Mac, where nothing puts a library before a test program: its own test is the last one here.
fn on_a_mac() -> bool {
    if cfg!(target_os = "macos") {
        println!("not run on a Mac: the library that moves the clock is Linux's");
    }
    cfg!(target_os = "macos")
}

#[test]
fn a_test_that_holds_code_to_a_limit_is_red_and_one_that_holds_its_clock_is_not() {
    if on_a_mac() {
        return;
    }
    let dir = TempFolder::new("clock");
    let tests =
        ["has_a_limit", "holds_its_clock", "waits_under_a_longer_limit", "starts_a_program", "fails_anyway"];
    let programs = [program(&dir, "toy", TOY, &tests)];
    let (said, passed) = within(whole(), &programs, &[], AN_HOUR, LONG).unwrap();
    assert!(!passed, "{said}");
    has_all(
        &said,
        &[
            "5 tests, each alone with the clock 3600 seconds later from one look at it on",
            // Look 1 sets the deadline.
            "weft-toy has_a_limit failed all 4 times that the clock was later from look 2 to 5 on, and neither time \
             that it was not. The first time it said:\n",
            "it gave up",
            "`#[tokio::test(start_paused = true)]`, `ManualClock`",
            "\n  cargo xtask shake --test has_a_limit",
        ],
    );
    // The last is told of by the runs beside the loops.
    for sound in &tests[1..] {
        assert!(!said.contains(sound), "{said}");
    }
    assert!(!said.contains("not tried"), "{said}");
}

#[test]
fn a_test_that_did_not_come_to_its_end_in_time_is_named_and_not_red() {
    if on_a_mac() {
        return;
    }
    let dir = TempFolder::new("clock-endless");
    let text = "#[test] fn endless() { loop { std::thread::park(); } }";
    let programs = [program(&dir, "toy", text, &["endless"])];
    for limit in [Duration::ZERO, Duration::from_secs(1)] {
        let (said, passed) = within(whole(), &programs, &[], LATER, limit).unwrap();
        assert!(passed, "{said}");
        let seconds = limit.as_secs();
        let untried = format!(
            "\nnone failed for it\n\nnot tried, or stopped before their end, as the {seconds} seconds were over:\n  look 2 \
             to 14: weft-toy endless"
        );
        assert!(said.ends_with(&untried), "{said}");
    }
}

/// What comes of a test whose runs end so, one after the other: `None` is stopped, `Some(true)` fails.
fn after(ends: &[Option<bool>]) -> (How, Vec<Option<usize>>) {
    let (runs, asked) = (Cell::new(0), Cell::new(Vec::new()));
    let run = |at| {
        let end = ends[runs.replace(runs.get() + 1)];
        asked.set([asked.take(), vec![at]].concat());
        let said = format!("run {}", runs.get());
        Ok(One { stopped: end.is_none().then_some(LONG), failed: end == Some(true), said })
    };
    (tried(&run, 7).unwrap(), asked.take())
}

#[test]
fn only_a_test_that_fails_each_time_with_the_jump_and_never_without_is_red() {
    let (fails, passes, stopped) = (Some(true), Some(false), None);
    let (red, asked) = after(&[fails, passes, passes, fails, fails, fails]);
    assert_eq!(red, How::Red("run 1".to_owned()));
    assert_eq!(asked, [Some(7), None, None, Some(7), Some(7), Some(7)]);
    for sound in [
        &[passes][..],
        &[fails, fails],
        &[fails, passes, fails],
        &[fails, passes, passes, passes],
        &[fails, passes, passes, fails, fails, passes],
    ] {
        assert_eq!(after(sound).0, How::Sound, "{sound:?}");
    }
    assert_eq!(after(&[stopped]).0, How::Untried);
    for once in [&[fails, stopped][..], &[fails, passes, passes, fails, stopped]] {
        assert_eq!(after(once).0, How::Once, "{once:?}");
    }
}

#[test]
fn a_test_that_failed_once_as_the_time_ran_out_is_named_and_not_red() {
    let came = vec![(("weft-toy", "b"), 3, How::Once), (("weft-toy", "a"), 3, How::Once)];
    let (said, passed) = judge("2 tests", Duration::from_secs(30), came);
    assert!(passed, "{said}");
    let once = "failed once, and it is not known whether they always do, as the 30 seconds were over:\n  look 3: \
                weft-toy a, weft-toy b";
    assert_eq!(said, format!("2 tests\nnone failed for it\n\n{once}"));
}

#[test]
fn a_quick_test_has_all_its_looks_before_a_slow_one_has_its_second() {
    let (start, second) = (Instant::now(), Duration::from_secs(1));
    let mut turns = vec![Turns::default(); 2];
    assert_eq!(next(&mut turns, start), Some((0, 2)));
    assert_eq!(next(&mut turns, start), Some((1, 2)));
    // The first goes on, the other takes no time.
    for look in LOOKS.skip(1) {
        turns[1].running.clear();
        assert_eq!(next(&mut turns, start + second), Some((1, look)));
    }
    assert_eq!(next(&mut turns, start + second), Some((0, 3)));
    turns[0].begun = LOOKS.count();
    assert_eq!(next(&mut turns, start + second), None);
}

#[test]
fn looks_are_told_by_where_they_begin_and_end() {
    assert_eq!(listed(&[4]), "4");
    assert_eq!(listed(&[3, 5, 6, 7, 9, 10]), "3, 5 to 7, 9 to 10");
}

#[test]
fn a_library_that_is_not_built_is_no_pass() {
    let dir = TempFolder::new("clock-unbuilt");
    let refused = built(&dir, "no C").unwrap_err().to_string();
    assert!(refused.starts_with("`cc` did not build what moves the clock:\n"), "{refused}");
}

#[test]
fn a_mac_is_told_that_it_was_left_out_and_no_test_is_nothing_to_tell() {
    assert_eq!(all(whole(), &[], &[]).unwrap(), None);
    if cfg!(target_os = "macos") {
        let dir = TempFolder::new("clock-mac");
        let programs = [program(&dir, "toy", "#[test] fn one() {}", &["one"])];
        assert_eq!(all(whole(), &programs, &[]).unwrap(), Some((NOT_HERE.to_owned(), true)));
    }
}
