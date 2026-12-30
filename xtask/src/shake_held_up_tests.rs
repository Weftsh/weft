use super::super::together::tests::has_all;
use super::super::{Program, list};
use super::*;
use crate::temp_folder::TempFolder;

const LONG: Duration = Duration::from_secs(120);

/// #2178 (`rename`) and #2253 (`accept4`), and both as they were mended. The limits are far under what a thread is held
/// up for, so a busy machine makes no red one green, and the others have none.
const TOY: &str = r#"
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{channel, Receiver};
    use std::time::{Duration, Instant};

    /// Whether another thread's file is there by then: it is as soon as the rename is done, before that is told.
    fn is_renamed(limit: Option<Duration>) -> bool {
        let at = std::env::temp_dir().join(format!("toy-{}", std::process::id()));
        let done = at.with_extension("done");
        std::fs::write(&at, "").unwrap();
        let (from, to, began) = (at, done.clone(), Instant::now());
        std::thread::spawn(move || std::fs::rename(from, to).unwrap());
        while !done.exists() && limit.is_none_or(|limit| began.elapsed() < limit) {
            std::thread::sleep(Duration::from_millis(5));
        }
        done.exists()
    }
    fn accepts() -> Receiver<()> {
        let (say, said) = channel();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        drop(TcpStream::connect(listener.local_addr().unwrap()).unwrap());
        std::thread::spawn(move || { listener.accept().unwrap(); let _ = say.send(()); });
        said
    }
    const LIMIT: Duration = Duration::from_millis(300);
    #[test] fn gives_a_rename_a_limit() { assert!(is_renamed(Some(LIMIT)), "no file yet"); }
    #[test] fn gives_an_accept_a_limit() { accepts().recv_timeout(LIMIT).expect("nobody called yet"); }
    #[test] fn waits_for_the_rename() { assert!(is_renamed(None)); }
    #[test] fn waits_for_the_accept() { accepts().recv().unwrap(); }
    /// As one that needs `sudo`, for who is not root.
    #[test] fn does_not_work_under_strace() {
        assert_eq!(tracer(&std::fs::read_to_string("/proc/self/status").unwrap()), "0", "traced");
    }
    fn tracer(status: &str) -> &str {
        status.lines().find_map(|line| line.strip_prefix("TracerPid:")).unwrap().trim()
    }
    #[test] fn starts_a_program() {
        assert_ne!(tracer(&std::fs::read_to_string("/proc/self/status").unwrap()), "0", "nothing holds this up");
        let program = std::process::Command::new("cat").arg("/proc/self/status").output().unwrap();
        assert_eq!(tracer(&String::from_utf8(program.stdout).unwrap()), "0", "the program is held up too");
    }
"#;

/// A package of its own whose tests are `text`, and all of them as `shake` has them.
fn package(dir: &Path, name: &str, text: &str) -> Batch {
    let manifest =
        format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n");
    let lock = format!("version = 4\n\n[[package]]\nname = \"{name}\"\nversion = \"0.0.0\"\n");
    std::fs::create_dir(dir.join("src")).unwrap();
    for (file, text) in [("Cargo.toml", manifest.as_str()), ("Cargo.lock", &lock), ("src/lib.rs", text)] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let selected = vec!["-p".to_owned(), name.to_owned()];
    let programs = list(dir, &selected).unwrap();
    let listed = programs.iter().flat_map(Program::listed).collect();
    Batch::of_tests(selected, listed, programs)
}

/// arm64 Linux has no `rename`, and there `strace` refuses the name unless a `?` says that it may be missing. No job runs
/// these tests on arm64 by itself, so this holds the text.
#[test]
fn each_way_to_rename_is_named_as_one_an_architecture_may_lack() {
    let trace = "-e 'trace=?rename,?renameat,?renameat2,accept4' ";
    let inject = "-e 'inject=?rename,?renameat,?renameat2:delay_enter=700000:when=1' \
                  -e inject=accept4:delay_exit=700000:when=1 ";
    for (held, inject) in [(Some(HELD), inject), (None, "")] {
        let script = script("strace", held);
        assert!(script.ends_with(&format!(" -o /dev/null {trace}{inject}\"$@\"\n")), "{script}");
    }
}

/// Whether `strace` holds nothing up here, which only a person's machine may say: in CI its test then fails.
fn cannot(said: &str) -> bool {
    let cannot = said.contains(NO_STRACE);
    assert!(!cannot || std::env::var_os("CI").is_none() || cfg!(target_os = "macos"), "{said}");
    if cannot {
        println!("not run: {said}");
    }
    cannot
}

#[test]
fn a_test_with_a_limit_on_another_thread_is_red_and_one_that_waits_for_it_or_starts_a_program_is_not() {
    let dir = TempFolder::new("held-up");
    let toy = package(&dir, "toy", TOY);
    let (said, passed) = within(&dir, &toy, "strace", false, LONG).unwrap();
    if cannot(&said) {
        return;
    }
    assert!(!passed, "{said}");
    has_all(
        &said,
        &[
            "6 tests, each once with the first `rename` and the first `accept4` of each thread held up for 0.7 seconds",
            "\n\ntoy gives_a_rename_a_limit failed in 3 of its 3 runs alone, with no loops and no other test \
             beside it, while one of its threads was held up for 0.7 seconds. The first time it said:\n",
            "no file yet",
            "nobody called yet",
            "Wait for the thing the test needs itself",
            "let the stand-in answer inside the wait, or hold the clock",
            "A wider limit is no fix.\n\nTo run them so again:\n  cargo xtask shake --test gives_a_rename_a_limit\n  \
             cargo xtask shake --test gives_an_accept_a_limit",
        ],
    );
    let untried = "\n\nfailed each time with nothing held up too, so not tried: a test does under `strace` that needs `sudo`, \
                   and one that always does is red beside the loops:\n  toy does_not_work_under_strace";
    assert!(said.ends_with(untried), "{said}");
    for sound in ["waits_for_the_rename", "waits_for_the_accept", "starts_a_program"] {
        assert!(!said.contains(sound), "{said}");
    }
}

#[test]
fn a_test_that_did_not_come_to_its_end_in_time_is_named_and_not_red() {
    let dir = TempFolder::new("held-up-endless");
    let endless = package(&dir, "endless", "#[test] fn endless() { loop { std::thread::park(); } }");
    let (said, passed) = within(&dir, &endless, "strace", false, Duration::from_secs(1)).unwrap();
    if cannot(&said) {
        return;
    }
    assert!(passed, "{said}");
    has_all(
        &said,
        &["\nnone failed for it\n\nnot tried, or stopped before their end, as the time was over after "],
    );
    assert!(said.ends_with(" seconds:\n  endless endless"), "{said}");
}

/// `false` is there and does nothing it is told, as a `strace` that may not trace. The package is none, so a start of
/// nextest would fail.
#[test]
fn a_strace_that_is_missing_or_may_not_trace_is_said_and_red_only_in_ci() {
    let nowhere = Path::new("/nowhere");
    let listed = BTreeSet::from([("weft-toy".to_owned(), "one".to_owned())]);
    let batch = Batch::of_tests(Vec::new(), listed, Vec::new());
    for strace in ["no-strace-here", "false"] {
        let here = within(nowhere, &batch, strace, false, LONG).unwrap();
        assert_eq!(here, (format!("left out; CI does it: {NO_STRACE}"), true));
        let in_ci = within(nowhere, &batch, strace, true, LONG).unwrap();
        assert_eq!(in_ci, (format!("not run, and in CI it has to: {NO_STRACE}"), false));
    }
}

#[test]
fn scenarios_are_left_to_the_loops() {
    let batch = Batch { of: Of::Scenarios, ..Batch::of_tests(Vec::new(), BTreeSet::new(), Vec::new()) };
    assert_eq!(all(Path::new("/nowhere"), &batch).unwrap(), None);
}

/// What nextest leaves of `weft-toy one`, whose runs `failed` or did not.
fn ended(failed: &[bool], stopped: bool, success: bool) -> Ended {
    let line = |(run, failed): (usize, &bool)| {
        let event = if *failed { "failed" } else { "ok" };
        format!(
            "{{\"type\":\"test\",\"event\":\"{event}\",\"name\":\"weft-toy@stress-{run}$one\",\"stdout\":\"late\"}}\n"
        )
    };
    let json = failed.iter().enumerate().map(line).collect();
    let log = "error: it broke off".to_owned();
    Ended { of: Of::Tests, json, log, stopped: stopped.then_some(LONG), success }
}

fn told(runs: &[Ended]) -> (String, bool) {
    judge("1 test", &BTreeSet::from([("weft-toy".to_owned(), "one".to_owned())]), runs)
}

#[test]
fn a_run_that_gave_no_answer_for_a_test_is_no_pass() {
    let fails = || ended(&[true], false, false);
    for success in [true, false] {
        let nothing = || ended(&[], false, success);
        for runs in [vec![nothing()], vec![fails(), nothing()], vec![fails(), fails(), nothing()]] {
            let (said, passed) = told(&runs);
            assert!(!passed && said.ends_with("its last lines were\nerror: it broke off"), "{said}");
        }
    }
    assert!(!told(&[ended(&[false], false, false)]).1);
}

/// Of all tests on `main`, one of the control plane's failed only beside 23 others, where it waited too long for its turn.
#[test]
fn only_a_test_that_fails_alone_and_not_always_with_nothing_held_up_is_red() {
    let beside = || ended(&[true], false, false);
    let alone = || ended(&[false, true, false], false, false);
    let (said, passed) = told(&[beside(), ended(&[false, false, false], false, true)]);
    let never = "1 test\nnone failed for it\n\nfailed once beside others and never alone, so not red:\n  weft-toy one";
    assert_eq!((said.as_str(), passed), (never, true));
    for with_nothing in [ended(&[false; 3], false, true), ended(&[true, false, true], false, false)] {
        let (said, passed) = told(&[beside(), alone(), with_nothing]);
        assert!(!passed && said.contains("weft-toy one failed in 1 of its 3 runs alone, "), "{said}");
    }
    let (said, passed) = told(&[beside(), alone(), ended(&[true; 3], false, false)]);
    assert!(passed && said.contains("failed each time with nothing held up too, so not tried: "), "{said}");
    let stopped = || ended(&[], true, false);
    for (runs, unknown) in [
        (vec![beside(), stopped()], "failed once beside others, and it is not known whether they do alone"),
        (vec![beside(), alone(), stopped()], "it is not known whether they do with nothing held up"),
    ] {
        let (said, passed) = told(&runs);
        let over = format!("{unknown}, as the time was over after 120 seconds:\n  weft-toy one");
        assert!(passed && said.ends_with(&over), "{said}");
    }
}
