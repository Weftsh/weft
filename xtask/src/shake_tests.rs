use super::*;
use crate::changelog::repo::Repo;
use crate::images;
use crate::own_tree::{file, whole};
use crate::web_suites::Suite;

fn tests<C: FromIterator<Test>>(names: &[(&str, &str)]) -> C {
    names.iter().map(|(package, name)| ((*package).to_owned(), (*name).to_owned())).collect()
}

/// What `args` are refused with here. What is read for that runs these tests when it changes (`READ_BY_TESTS`): the feature
/// file a test names, the scripts' tests and what `web/` runs of them.
pub(super) fn refused(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    run(whole(), &args).unwrap_err().to_string()
}

#[test]
fn asks_nextest_for_each_test_by_its_package_and_whole_name() {
    let chosen: Vec<Test> =
        tests(&[("weft-domain", "one"), ("weft-domain", "two"), ("weft-router", "one"), ("x", "$case")]);
    let selected = [
        ["-p", "weft-domain", "-E", "package(=weft-domain) and test(/(^|::)(one|two)$/)"],
        ["-p", "weft-router", "-E", "package(=weft-router) and test(/(^|::)(one)$/)"],
    ];
    assert_eq!(selection(&chosen), selected.concat());
}

/// A workspace of one package, whose `main` moved on after the change began.
#[test]
fn takes_the_tests_of_the_files_the_change_adds_or_edits_and_no_others() {
    let root = std::env::temp_dir().join(format!("weft-xtask-shake-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&root));
    std::fs::create_dir_all(root.join("one/src")).unwrap();
    // A Mac's temporary directory is a link, and cargo says where the packages are without it.
    let root = root.canonicalize().unwrap();
    let write = |file: &str, text: &str| std::fs::write(root.join(file), text).unwrap();
    let git = |args: &str| {
        let who = ["-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"];
        let args: Vec<&str> = who.into_iter().chain(args.split(' ')).collect();
        let output = command(&root, "git", &args, &[]).unwrap().output().unwrap();
        assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
    };
    write("Cargo.toml", "[workspace]\nmembers = [\"one\"]\nresolver = \"2\"\n");
    write("one/Cargo.toml", "[package]\nname = \"one\"\nversion = \"0.0.0\"\nedition = \"2021\"\n");
    write("one/src/lib.rs", "#[test] fn edited() {}");
    write("one/src/same.rs", "#[test] fn untouched() {}");
    write("one/src/gone.rs", "#[test] fn deleted() {}");
    for step in ["init -q -b main", "add .", "commit -qm first", "checkout -qb change"] {
        git(step);
    }
    write("one/src/lib.rs", "#[test] fn edited() { }");
    std::fs::remove_file(root.join("one/src/gone.rs")).unwrap();
    for step in ["commit -qam change", "checkout -q main"] {
        git(step);
    }
    write("one/src/same.rs", "#[test] fn untouched() { }");
    for step in ["commit -qam on", "checkout -q change"] {
        git(step);
    }
    write("one/src/new.rs", "#[test] fn added() {}");
    let found = tests_of(&root, &since(&root, "main").unwrap()).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(found, tests(&[("one", "added"), ("one", "edited")]));
}

/// Whether CI shakes a pull request that writes `text` to `file`, as its plan sees it: `HEAD` is the merge GitHub made of
/// `main` and the branch, and `main` got a Rust test after the branch began, which `pull_request.base.sha` often lacks.
/// It got a dashboard scenario and a script's test as well.
pub(super) fn planned_for(name: &str, file: &str, text: &str) -> Wanted {
    planned_after(name, &|repo| repo.write(file, text))
}

fn planned_after(name: &str, change: &dyn Fn(&Repo)) -> Wanted {
    let repo = Repo::new(&format!("shake-{name}"));
    repo.write("Cargo.toml", "[workspace]\nmembers = [\"one\", \"runc\"]\nresolver = \"2\"\n");
    for (dir, package) in [("one", "one"), ("runc", containers::CRATE)] {
        let manifest = format!("[package]\nname = \"{package}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n");
        repo.write(&format!("{dir}/Cargo.toml"), &manifest);
        repo.write(&format!("{dir}/src/lib.rs"), "#[test] fn there() {}");
    }
    let scripted = "crates/features/src/scripted.rs";
    repo.write(scripted, &std::fs::read_to_string(file(scripted)).unwrap());
    repo.write("specs/features/there.feature", "Feature: A\n  Scenario: There\n    Given a shop\n");
    let page = "@browser\nFeature: B\n  Scenario: Page\n    Given a page\n";
    repo.write("specs/features/dashboard/there.feature", page);
    with_script_tests(&repo);
    repo.commit("Two packages");
    let base = repo.git(&["rev-parse", "main"]);
    repo.git(&["checkout", "-q", "-b", "change"]);
    change(&repo);
    repo.commit("The change");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("one/src/mains.rs", "#[test] fn of_main() {}");
    repo.write("specs/features/dashboard/mains.feature", page);
    repo.write("tools/lib/mains_test.sh", "true\n");
    repo.commit("Main goes on");
    repo.merge("main", 1, "change");
    let behind = changed_files(&repo.dir, &base).unwrap().unwrap();
    assert!(behind.contains(&"one/src/mains.rs".to_owned()), "{behind:?}");
    for event in [None, Some("push"), Some("workflow_dispatch")] {
        assert_eq!(wanted(&repo.dir, event).unwrap(), Wanted::default(), "{event:?}");
    }
    wanted(&repo.dir, Some("pull_request")).unwrap()
}

/// Gives `repo` a script with its test, one of node's that a script under `web/` runs, and what says so.
pub(super) fn with_script_tests(repo: &Repo) {
    for (folder, _) in Suite::ALL.map(Suite::at) {
        let manifest = format!("{folder}/package.json");
        repo.write(&manifest, &std::fs::read_to_string(file(&manifest)).unwrap());
    }
    for file in ["tools/lib/there.sh", "tools/lib/there_test.sh", "tools/walk/browser.test.mjs"] {
        repo.write(file, "");
    }
}

fn wanted_for(name: &str, file: &str, text: &str) -> bool {
    planned_for(name, file, text).here
}

#[test]
fn ci_shakes_a_pull_request_that_adds_or_edits_a_file_with_a_test_and_only_that() {
    assert!(wanted_for("adds", "one/src/new.rs", "#[test] fn added() {}"));
    assert!(wanted_for("edits", "one/src/lib.rs", "#[test] fn there() { }"));
}

/// The base GitHub names trailed `main` in five runs of eight: from it, #761 had 24 files with tests, all of them main's.
#[test]
fn ci_does_not_shake_a_pull_request_for_the_tests_main_got_meanwhile() {
    assert!(!wanted_for("none", "one/src/new.rs", "pub fn no_test() {}"));
    assert!(!wanted_for("words", "README.md", "#[test] fn in_words() {}"));
}

#[test]
fn ci_does_not_shake_a_pull_request_whose_tests_would_not_run_there() {
    assert!(!wanted_for("root", "runc/src/lib.rs", "#[test] fn there() { }"));
    assert!(!wanted_for(
        "macro",
        "one/src/new.rs",
        "macro_rules! m { ($case:ident) => { #[test] fn $case() {} } }"
    ));
}

#[test]
fn ci_shakes_a_pull_request_for_a_container_test_it_adds_or_edits_and_not_for_one_beside_what_it_changes() {
    let only = Wanted { containers: true, ..Wanted::default() };
    let there = "#[test] fn there() {}";
    assert_eq!(planned_for("runc-edits", "runc/src/lib.rs", "#[test] fn there() { }"), only);
    assert_eq!(planned_for("runc-adds", "runc/src/new.rs", "#[test] fn added() {}"), only);
    let beside = format!("{there}\nfn helper() {{}}");
    assert_eq!(planned_for("runc-beside", "runc/src/lib.rs", &beside), Wanted::default());
    let macros = format!("{there}\nmacro_rules! m {{ ($case:ident) => {{ #[test] fn $case() {{}} }} }}");
    assert_eq!(planned_for("runc-macro", "runc/src/lib.rs", &macros), Wanted::default());
}

#[test]
fn ci_shakes_a_pull_request_for_a_scenario_of_weft_features_and_not_for_one_run_elsewhere() {
    let scenario = |tag: &str| format!("{tag}\nFeature: A\n  Scenario: One\n    Then it is there\n");
    assert!(wanted_for("scenario", "specs/features/a.feature", &scenario("")));
    assert!(!wanted_for("dashboard", "specs/features/dashboard/a.feature", &scenario("@browser")));
    assert!(!wanted_for("site", "specs/features/site/a.feature", &scenario("@browser")));
    assert!(!wanted_for("script", "specs/features/a.feature", &scenario("@load")));
    assert!(!wanted_for("pending", "specs/features/a.feature", &scenario("@pending")));
}

#[test]
fn ci_shakes_a_pull_request_that_changes_only_a_step_for_a_scenario_that_uses_it() {
    let step = |words: &str| format!("#[given(\"{words}\")]\nfn a() {{}}\n");
    assert!(wanted_for("step", "crates/features/src/steps/shop.rs", &step("a shop")));
    assert!(!wanted_for("unused", "crates/features/src/steps/shop.rs", &step("a cellar")));
}

#[test]
fn ci_shakes_a_pull_request_for_a_scripts_test_it_adds_or_edits_and_not_for_the_script_alone() {
    let edited = "true\n";
    assert!(wanted_for("script-adds", "tools/factory/new_test.py", edited));
    assert!(wanted_for("script-edits", "tools/lib/there_test.sh", edited));
    assert!(wanted_for("script-node", "tools/walk/new.test.mjs", edited));
    assert!(!wanted_for("script-alone", "tools/lib/there.sh", edited));
    assert!(!wanted_for("script-web", "tools/walk/browser.test.mjs", edited));
    let gone = |repo: &Repo| std::fs::remove_file(repo.dir.join("tools/lib/there_test.sh")).unwrap();
    assert!(!planned_after("script-gone", &gone).here);
}

/// The job then stops on the commit it has not, and says so.
#[test]
fn ci_shakes_a_pull_request_whose_main_is_not_there() {
    let repo = Repo::new("shake-shallow");
    repo.branch("change", "main", &["The change"]);
    let shallow = repo.shallow("change", "1");
    let all = Wanted { here: true, dashboard: true, containers: true };
    assert_eq!(wanted(&shallow.dir, Some("pull_request")).unwrap(), all);
    assert_eq!(wanted(&shallow.dir, Some("push")).unwrap(), Wanted::default());
}

#[test]
fn refuses_what_it_cannot_run_and_says_why() {
    let unknown = refused(&["--base", "0123456789012345678901234567890123456789"]);
    assert!(unknown.contains("is no commit this clone has: `git fetch` it"), "{unknown}");
    // The name stands here in strings alone, which make no test.
    let nothing = refused(&["--test", "tests::no_test_has_this_name"]);
    assert_eq!(nothing, "no Rust file has a test named no_test_has_this_name");
    let scenarios = refused(&["--test", SCENARIOS]);
    assert!(scenarios.starts_with(&format!("{SCENARIOS} is left out, so nothing ran\n")), "{scenarios}");
    assert!(scenarios.ends_with("`cargo xtask shake --scenario <file>:<line>` runs one"), "{scenarios}");
    assert_eq!(refused(&["--test"]), USAGE);
    assert_eq!(refused(&["--test", ""]), USAGE);
    for args in
        [&["--scenario"][..], &["--scenario", "a.feature:1", "--test"], &["--scenario", "a", "--test", "b"]]
    {
        assert_eq!(refused(args), USAGE);
    }
}

#[test]
fn leaves_out_what_needs_root_or_builds_images_and_the_scenarios() {
    for (package, name) in [(containers::CRATE, "any"), (images::CRATE, "any"), ("weft-features", SCENARIOS)]
    {
        assert!(left_out(package, name).is_some(), "{package} {name}");
    }
    assert_eq!(left_out("weft-features", "any"), None);
    assert!(
        left_out("weft-features", SCENARIOS).unwrap().contains("cargo xtask shake --scenario <file>:<line>")
    );
}

/// Three tests as nextest 0.9.154 wrote them down, `slow` cut off in its second run: SIGTERM at the limit.
const JSON: &str = r#"
{"type":"suite","event":"started","test_count":3}
{"type":"test","event":"started","name":"toy::bin/toy@stress-0$tests::slow"}
{"type":"test","event":"ok","name":"toy::bin/toy@stress-0$tests::quick","exec_time":0.007}
{"type":"test","event":"failed","name":"toy::bin/toy@stress-0$tests::bad","exec_time":0.01,"stdout":"\nthread 'tests::bad' panicked at src/lib.rs:5:46:\nwords of it\n"}
{"type":"test","event":"ok","name":"toy::bin/toy@stress-0$tests::slow","exec_time":3.009}
{"type":"test","event":"failed","name":"toy::bin/toy@stress-1$tests::bad","exec_time":0.011,"stdout":"later words"}
{"type":"test","event":"ok","name":"toy::bin/toy@stress-1$tests::quick","exec_time":0.011}
{"type":"test","event":"failed","name":"toy::bin/toy@stress-1$tests::slow","exec_time":1.426,"stdout":""}
"#;
const LOG: &str = "
        FAIL [   0.006s] [ 1/10] (1/3) toy::bin/toy tests::bad
        PASS [   0.007s] [ 1/10] (2/3) toy::bin/toy tests::quick
        PASS [   3.012s] [ 1/10] (3/3) toy::bin/toy tests::slow
        FAIL [   0.018s] [ 2/10] (1/3) toy::bin/toy tests::bad
        PASS [   0.015s] [ 2/10] (2/3) toy::bin/toy tests::quick
  Cancelling due to signal: 1 test still running
     SIGTERM [   2.662s] [ 2/10] (3/3) toy::bin/toy tests::slow
";

fn ended(json: &str, stopped: bool, success: bool) -> Ended {
    let stopped = stopped.then_some(LIMIT);
    Ended { of: Of::Tests, json: json.to_owned(), log: LOG.to_owned(), stopped, success }
}

#[test]
fn a_test_stopped_at_the_limit_has_not_failed_and_one_that_failed_before_it_has() {
    let listed: BTreeSet<Test> =
        tests(&[("toy", "tests::bad"), ("toy", "tests::quick"), ("toy", "tests::slow")]);
    let stopped = ended(JSON, true, false);
    let ran: Vec<_> =
        stopped.ran(&listed).into_iter().map(|((_, name), ran)| (name, ran.runs, ran.failed)).collect();
    let expected = [("tests::bad", 2, 2), ("tests::quick", 2, 0), ("tests::slow", 1, 0)];
    assert_eq!(ran, expected.map(|(name, runs, failed)| (name.to_owned(), runs, failed)));
    let (said, passed) = stopped.judge(&listed);
    assert!(!passed);
    for part in [
        "3 tests ran, 1 to 2 times each; stopped at 45 seconds\nfewer than 5 runs say little",
        "toy tests::bad failed in 2 of its 2 runs. The first time it said:\nthread 'tests::bad' panicked",
        "words of it",
        "`ManualClock`",
        "A wider limit is not a fix",
        "\n  cargo xtask shake --test bad",
    ] {
        assert!(said.contains(part), "{part} is not in: {said}");
    }
    assert!(!said.contains("later words") && !said.contains("--test slow"), "{said}");
}

#[test]
fn is_stopped_at_the_limit_or_once_something_came_to_its_end_and_never_after_the_ceiling() {
    let begun = "{\"type\":\"suite\",\"event\":\"started\"}\n{\"type\":\"test\",\"event\":\"started\"}\n{\"type\":\"te";
    let over = |spent, json| {
        is_over(Duration::from_secs(spent), LIMIT, CEILING, Of::Tests.tried(json, &BTreeSet::new()))
    };
    assert!(!over(44, JSON) && over(45, JSON));
    for none_ended in ["", begun] {
        assert!(!over(45, none_ended) && !over(179, none_ended) && over(180, none_ended));
    }
}

#[test]
fn a_stop_with_no_failure_passes_and_names_what_never_got_to_its_end() {
    let without: String =
        JSON.lines().filter(|line| !line.contains("bad")).map(|l| format!("{l}\n")).collect();
    let listed: BTreeSet<Test> =
        tests(&[("toy", "tests::quick"), ("toy", "tests::slow"), ("toy", "tests::endless")]);
    let (said, passed) = ended(&without, true, false).judge(&listed);
    assert!(passed, "{said}");
    assert!(said.contains("2 tests ran, 0 to 2 times each"), "{said}");
    assert!(said.contains("\nnever got to its end: toy tests::endless\nnone failed"), "{said}");
}

/// They are few and the pull request's own, so each is to have had a run: one that hangs is not passed for the others'.
#[test]
fn a_container_test_that_never_got_to_its_end_is_red_though_another_one_did() {
    let without: String =
        JSON.lines().filter(|line| !line.contains("bad")).map(|l| format!("{l}\n")).collect();
    let ended = Ended { of: Of::Containers, ..ended(&without, true, false) };
    let mut listed = tests(&[("toy", "tests::quick"), ("toy", "tests::slow")]);
    assert!(Of::Containers.tried(&without, &listed) && ended.judge(&listed).1);
    listed.insert(("toy".to_owned(), "tests::endless".to_owned()));
    // Nor is it stopped before the ceiling, so that one which is only slow gets there.
    assert!(!Of::Containers.tried(&without, &listed) && Of::Tests.tried(&without, &listed));
    let (said, passed) = ended.judge(&listed);
    assert!(!passed && !said.contains("none failed"), "{said}");
    assert!(said.contains("\nnever got to its end: toy tests::endless\nnot every test had a run"), "{said}");
}

/// Without the stop, an end with no answer is a failure, whatever nextest's own status.
#[test]
fn never_passes_for_want_of_results() {
    let listed: BTreeSet<Test> = tests(&[("toy", "tests::quick")]);
    let ten = |event: &str| -> String {
        let line =
            |run| format!(r#"{{"type":"test","event":"{event}","name":"toy@stress-{run}$tests::quick"}}"#);
        (0..RUNS).map(|run| line(run) + "\n").collect()
    };
    assert_eq!(
        ended(&ten("ok"), false, true).judge(&listed),
        ("1 test ran, 10 times each\nnone failed".to_owned(), true)
    );
    for (json, success) in [("", true), ("", false), (JSON, true), (ten("ok").as_str(), false)] {
        let (said, passed) = ended(json, false, success).judge(&listed);
        assert!(!passed && !said.contains("none failed"), "{said}");
    }
}

/// `tools/factory/brief.py` reads there what failed, and its own test reads the same file.
#[test]
fn says_what_failed_in_the_lines_the_factorys_brief_reads() {
    let lines = std::fs::read_to_string(file("tools/factory/shake_lines_test.txt")).unwrap();
    let (red, quiet) = lines.split_once("# Nothing did:\n").unwrap();
    let [red, quiet] =
        [red, quiet].map(|part| part.lines().filter(|line| !line.starts_with('#')).collect::<Vec<_>>());

    // One that failed in so many of its runs, stopped at the limit or not.
    let said = |of, package: &str, name: &str, (failed, runs), stopped: bool| {
        let test = (package.to_owned(), name.to_owned());
        let listed = BTreeSet::from([test.clone()]);
        let ran = [(test, results::Ran { runs, failed, words: "why".to_owned() })].into();
        let stopped = stopped.then_some(LIMIT);
        results::Runs { of, ran, runner: "nextest", log: "", stopped, success: failed == 0 }.judge(&listed)
    };
    let script = |file, ran, stopped| said(Of::Scripts, file, "", ran, stopped);
    let browser = |failed: usize| {
        let place = "specs/features/dashboard/toy.feature";
        let one = serde_json::json!({"file": place, "line": 11, "runs": 2, "failed": failed, "first": "why"});
        let answer = serde_json::json!({"trouble": "a port is taken", "scenarios": [one]});
        in_a_browser::judge(&answer, LIMIT, &tests(&[(&format!("{place}:11"), "It opens")]))
    };
    let hung = JSON.replace("failed", "ok");
    let hung = Ended { of: Of::Containers, ..ended(&hung, true, false) };
    // No folder can be made under a file.
    let no_folder = file("Cargo.toml").join("run");
    let all = [
        said(Of::Tests, "weft-toy", "tests::bad", (6, 6), true),
        said(Of::Scenarios, "specs/features/toy.feature:49", "It waits, until it is built", (9, 10), false),
        said(Of::Scenarios, "weft-features", in_scenarios::THE_RUN, (1, 10), false),
        said(Of::Tests, "weft-toy", "tests::slow", (0, 0), true),
        hung.judge(&tests(&[("toy", "tests::quick"), ("toy", "tests::endless")])),
        ended("", false, false).judge(&tests(&[("weft-toy", "tests::slow")])),
        browser(1),
        browser(0),
        script("tools/lib/x_test.sh", (6, 6), true),
        script("tools/factory/x_test.py", (1, 10), false),
        script("tools/walk/x.test.mjs", (2, 10), false),
        in_scripts::all(whole(), &["tools/lib/off_test.sh".to_owned()], &no_folder, &|_, _| false),
        script("tools/lib/x_test.sh", (0, 10), false),
        script("tools/lib/x_test.sh", (0, 0), true),
    ];
    for (said, passed) in &all {
        assert_eq!(said.lines().any(|line| red.contains(&line)), !passed, "{said}");
    }
    for line in red.iter().chain(&quiet) {
        assert!(all.iter().any(|(said, _)| said.lines().any(|one| one == *line)), "shake never says: {line}");
    }
}
