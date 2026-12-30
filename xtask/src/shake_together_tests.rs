use std::process::Command;

use super::*;
use crate::own_tree::whole;
use crate::temp_folder::TempFolder;

const NO_TIME: Duration = Duration::ZERO;
const LONG: Duration = Duration::from_secs(120);

/// The test program rustc makes of `text`, whose tests are `tests`.
pub(in crate::shake) fn program(dir: &Path, name: &str, text: &str, tests: &[&str]) -> Program {
    let (file, path) = (dir.join(format!("{name}.rs")), dir.join(name));
    std::fs::write(&file, text).unwrap();
    let mut rustc = Command::new("rustc");
    rustc.args(["--test", "--edition", "2021", "-o"]).arg(&path).arg(&file).current_dir(whole());
    let built = rustc.output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    Program {
        package: format!("weft-{name}"),
        id: format!("weft-{name}::bin/{name}"),
        kind: "bin".to_owned(),
        name: name.to_owned(),
        path,
        cwd: dir.to_owned(),
        tests: tests.iter().map(|test| (*test).to_owned()).collect(),
    }
}

/// What is said of the programs, each of which had a run at least, and whether they passed.
fn told(programs: &[Program], env: &[(&'static str, String)], limit: Duration) -> (String, bool) {
    within(whole(), programs, env, limit, LONG).unwrap().unwrap()
}

pub(in crate::shake) fn has_all(said: &str, parts: &[&str]) {
    for part in parts {
        assert!(said.contains(part), "{part} is not in: {said}");
    }
}

const SHARED: &str = r#"
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    static SAID: AtomicUsize = AtomicUsize::new(0);
    fn say() { assert_eq!(SAID.fetch_add(1, SeqCst), 0, "somebody else said it"); }
    #[test] fn one() { say(); }
    #[test] fn other() { say(); }
"#;

#[test]
fn two_tests_that_share_a_static_are_red_and_named() {
    let dir = TempFolder::new("together-shared");
    let programs = [program(&dir, "toy", SHARED, &["one", "other"])];
    let (said, passed) = told(&programs, &[], LONG);
    assert!(!passed, "{said}");
    has_all(
        &said,
        &[
            "weft-toy::bin/toy: 2 tests ran in one process, 10 times",
            " of its 10 runs. The first time it said:\n",
            "somebody else said it",
            "These pass alone and fail in one process with each other: they share a static, a folder or a port. Give \
             each test its own, or let them take turns on a lock.",
            "\n  cargo test -p weft-toy --bin toy -- --exact one other",
        ],
    );
    // Whichever comes second fails, so each run has one that does.
    let failed = said.lines().filter_map(|line| line.strip_prefix("weft-toy ")?.split_once(" failed in "));
    let times: Vec<usize> =
        failed.map(|(_, rest)| rest.split(' ').next().unwrap().parse().unwrap()).collect();
    assert_eq!(times.iter().sum::<usize>(), RUNS, "{said}");
}

#[test]
fn two_tests_that_share_nothing_are_green_and_get_what_nextest_gives_them() {
    let dir = TempFolder::new("together-apart");
    let text = r#"
        fn var(name: &str) -> String { std::env::var(name).unwrap() }
        #[test] fn is_where_its_package_is() {
            let here = std::env::current_dir().unwrap();
            assert_eq!(std::path::Path::new(&var("CARGO_MANIFEST_DIR")).canonicalize().unwrap(), here);
            assert!(here.join("toy.rs").exists());
        }
        #[test] fn has_a_database_and_a_folder_of_its_own() {
            assert_eq!(var("WEFT_TEST_DATABASE_URL"), "postgres://toy");
            std::fs::create_dir(std::env::temp_dir().join("left-by-each-run")).unwrap();
        }
        #[test] fn is_not_chosen() { panic!("nobody asked") }
    "#;
    let chosen = ["is_where_its_package_is", "has_a_database_and_a_folder_of_its_own"];
    let programs = [program(&dir, "toy", text, &chosen)];
    let env = [(postgres::URL_VAR, "postgres://toy".to_owned())];
    let expected = "weft-toy::bin/toy: 2 tests ran in one process, 10 times\nnone failed";
    assert_eq!(told(&programs, &env, LONG), (expected.to_owned(), true));
    assert!(
        again(&programs[0], &env)
            .starts_with("WEFT_TEST_DATABASE_URL=<a Postgres's url> cargo test -p weft-toy ")
    );
}

/// Its program is not there, so to start it would fail.
#[test]
fn one_test_alone_starts_nothing() {
    let gone = Path::new("/nowhere/toy");
    let alone = Program {
        package: "weft-toy".to_owned(),
        id: "weft-toy".to_owned(),
        kind: "lib".to_owned(),
        name: "toy".to_owned(),
        path: gone.to_owned(),
        cwd: whole().to_owned(),
        tests: ["alone".to_owned()].into(),
    };
    assert_eq!(all(whole(), &[alone], &[]).unwrap(), None);
}

#[test]
fn a_program_that_never_ends_is_stopped_and_red_and_the_next_one_has_its_run() {
    let dir = TempFolder::new("together-endless");
    let text = "#[test] fn quick() {}\n#[test] fn endless() { loop { std::thread::park(); } }";
    let programs = [
        program(&dir, "stuck", text, &["quick", "endless"]),
        program(&dir, "toy", "#[test] fn one() {}\n#[test] fn other() {}", &["one", "other"]),
    ];
    let ceiling = Duration::from_secs(6);
    let (said, passed) = within(whole(), &programs, &[], NO_TIME, ceiling).unwrap().unwrap();
    assert!(!passed, "{said}");
    has_all(
        &said,
        &[
            "weft-stuck::bin/stuck ended with no answer for every test: it was stopped after ",
            " seconds, and these had not come to their end: endless\n",
            "\n  cargo test -p weft-stuck --bin stuck -- --exact endless quick",
            "weft-toy::bin/toy: 2 tests ran in one process, 1 time\nnone failed",
        ],
    );
}

/// The one that never ends takes what is left of the time, so the runs alone are stopped at their first look. The tests
/// wait for each other, or one alone could have ended by then.
#[test]
fn a_test_whose_run_alone_was_stopped_is_not_said_to_fail_or_pass_alone() {
    let dir = TempFolder::new("together-untried");
    let shared = r#"
        static BOTH: std::sync::Barrier = std::sync::Barrier::new(2);
        fn say() { BOTH.wait(); panic!("somebody else said it"); }
        #[test] fn one() { say(); }
        #[test] fn other() { say(); }
    "#;
    let endless = "#[test] fn quick() {}\n#[test] fn endless() { loop { std::thread::park(); } }";
    let programs = [
        program(&dir, "toy", shared, &["one", "other"]),
        program(&dir, "stuck", endless, &["quick", "endless"]),
    ];
    // On a machine with one processor they would not run side by side.
    let env = [("RUST_TEST_THREADS", "2".to_owned())];
    let (said, passed) = within(whole(), &programs, &env, NO_TIME, Duration::from_secs(6)).unwrap().unwrap();
    assert!(!passed, "{said}");
    let (toy, _) = said.split_once("\n\nweft-stuck::bin/stuck: ").unwrap();
    has_all(
        toy,
        &[
            "somebody else said it",
            "\n\nNot known whether these pass alone, as that run was stopped before its end: one other",
            "\n  cargo test -p weft-toy --bin toy -- --exact one other",
        ],
    );
    for wrong in ["do not pass alone", "These pass alone"] {
        assert!(!toy.contains(wrong), "{toy}");
    }
}

#[test]
fn a_first_run_may_take_all_but_a_few_seconds_for_each_program_after_it() {
    let (ceiling, seconds) = (Duration::from_secs(180), Duration::from_secs);
    // The control plane's whole program took 108 seconds (#1922).
    assert!(may_take(ceiling, NO_TIME, 4) >= seconds(108));
    assert_eq!(may_take(ceiling, NO_TIME, 4), ceiling - RESERVE * 4);
    assert_eq!(may_take(ceiling, seconds(170), 0), seconds(10));
    // So many that nothing would be left for the first: it has an equal share.
    assert_eq!(may_take(ceiling, NO_TIME, 99), ceiling / 100);
    assert_eq!(may_take(ceiling, seconds(200), 1), NO_TIME);
}

/// It is told apart from one that shares something, or the advice sends its author to look for what is not there.
#[test]
fn a_test_that_fails_alone_too_is_said_to() {
    let dir = TempFolder::new("together-wrong");
    let text = "#[test] fn wrong() { panic!(\"always\") }\n#[test] fn right() {}";
    let (said, passed) = told(&[program(&dir, "toy", text, &["wrong", "right"])], &[], NO_TIME);
    assert!(!passed, "{said}");
    has_all(&said, &["weft-toy wrong failed in 1 of its 1 runs. ", "these do not pass alone: wrong"]);
    assert!(!said.contains("These pass alone"), "{said}");
}

#[test]
fn a_program_that_a_test_ends_is_no_pass() {
    let dir = TempFolder::new("together-ended");
    for (name, how) in [("quiet", "std::process::exit(0)"), ("loud", "std::process::abort()")] {
        let text = format!("#[test] fn ends_it() {{ {how} }}\n#[test] fn other() {{}}");
        let (said, passed) = told(&[program(&dir, name, &text, &["ends_it", "other"])], &[], LONG);
        assert!(!passed, "{said}");
        has_all(
            &said,
            &[
                "ended with no answer for every test: its last lines were\n",
                "2 tests ran in one process, 1 time\n",
            ],
        );
    }
}
