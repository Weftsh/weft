use crate::affected::Plan;
use crate::own_tree::{file, whole};
use crate::test_programs::program;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{DIRS, LINUX_ONLY, Pace, left_out_on_a_mac, run_tests, shape};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xtask-tools-lib-{label}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(dir.join("tools/lib")).unwrap();
    std::fs::create_dir_all(dir.join("tools/factory")).unwrap();
    dir
}

#[test]
fn passes_the_repos_own_tools_lib() {
    assert_eq!(shape(whole()), Vec::<String>::new());
}

/// Without it, a path compared as only Linux allows is found first on a Mac, after the merge (issue 887). `cargo test`,
/// where nextest is missing, has nothing that runs `linked-tmp.sh`.
#[test]
fn the_tests_of_what_runs_on_a_mac_get_a_temporary_folder_that_is_a_link() {
    let tmp = std::env::temp_dir();
    if std::env::var_os("NEXTEST").is_some() {
        assert!(tmp.is_symlink(), "{} is no link: .config/nextest.toml runs linked-tmp.sh", tmp.display());
    }
    let config = std::fs::read_to_string(file(".config/nextest.toml")).unwrap();
    let filters: Vec<&str> = config
        .split("\n[")
        .filter(|section| section.contains("\nsetup = \"linked-tmp\""))
        .flat_map(str::lines)
        .filter(|line| line.starts_with("filter = "))
        .collect();
    for krate in ["xtask", "weft-cli", "weft-folders"] {
        let named = format!("package({krate})");
        assert!(filters.iter().any(|filter| filter.contains(&named)), "{krate} gets no link: {filters:?}");
    }
}

/// Without `terminate-after` nothing ends a test that hangs: CI stops the whole job after its 15 to 25 minutes and names
/// no test, and a person's own run never ends (issue 2288).
#[test]
fn a_test_that_hangs_is_ended_and_named_before_ci_stops_the_job() {
    let config = std::fs::read_to_string(file(".config/nextest.toml")).unwrap();
    let step = 60 * u64::from(Plan::EVERYTHING.gate_minutes());
    let every = ended_before(step, &config, "profile.default]").unwrap();
    ended_before(step, &config, "package(weft-features)").unwrap();
    // What waits long on purpose still fails with its own words, and a shake still ends by its own limit.
    for (path, waits) in [
        ("crates/adapters/runc/src/memory_stops_tests.rs", "const FILLS_WITHIN: Duration = "),
        ("xtask/src/shake.rs", "const CEILING: Duration = "),
    ] {
        let code = std::fs::read_to_string(file(path)).unwrap();
        let waits = number_after(&code, &format!("{waits}Duration::from_secs(")).expect(path);
        assert!(every > waits, "a test is ended after {every} s, and {path} waits {waits} s");
    }
    let mac = limit_on_a_mac(&std::fs::read_to_string(file(".github/workflows/mac.yml")).unwrap()).unwrap();
    ended_before(mac, &config, "test(passes_the_repos_own_tools_lib)").unwrap();
    // It would leave servers running in the vendor's account, paid for.
    let cloud = ended_after(&config, "package(weft-adapter-cloud) and test(on_real_)");
    assert_eq!(cloud, Ok(None), "a case in a real cloud account is ended before its servers are removed");
}

/// A section of `.config/nextest.toml` that ends a test after `periods` times `period`.
fn section(period: &str, periods: u64) -> String {
    format!("[profile.default]\nslow-timeout = {{ period = \"{period}\", terminate-after = {periods} }}\n")
}

#[test]
fn a_limit_on_a_mac_is_held_to_the_step_that_runs_it_there() {
    let step = "\n      - name: The tests of xtask\n        timeout-minutes: 15\n        run: tests\n";
    let ends = |periods| ended_before(limit_on_a_mac(step)?, &section("60s", periods), "profile.default]");
    assert_eq!(ends(12), Ok(12 * 60));
    for periods in [15, 17] {
        assert!(ends(periods).is_err_and(|why| why.contains("stops the step after 900 s")), "{periods}");
    }
    let next = "\n      - name: Another\n        timeout-minutes: 15\n";
    for none in [step.replace("15", "${{ x }}"), step.replace("timeout", "no") + next, next.to_owned()] {
        assert!(limit_on_a_mac(&none).is_err(), "{none}");
    }
}

#[test]
fn a_period_in_another_unit_is_not_read_as_seconds() {
    let read = |period| ended_after(&section(period, 10), "profile.default]");
    assert_eq!(read("60s"), Ok(Some(600)));
    for other in ["20m", "1h", "500ms", "1m 30s"] {
        assert!(read(other).is_err_and(|why| why.contains("a period in seconds")), "{other}");
    }
}

/// After how many seconds `config` ends a test, which is before its step is stopped after `step` seconds.
fn ended_before(step: u64, config: &str, named: &str) -> Result<u64, String> {
    let limit = ended_after(config, named)?;
    let late = format!("{named}: a test is ended after {limit:?} s, and CI stops the step after {step} s");
    limit.filter(|limit| *limit < step).ok_or(late)
}

/// After how many seconds `config` ends a test, by the section that holds `named`, or that it never does.
fn ended_after(config: &str, named: &str) -> Result<Option<u64>, String> {
    let limit = config
        .split("\n[")
        .filter(|section| section.lines().any(|line| !line.starts_with('#') && line.contains(named)))
        .find_map(|section| section.lines().find(|line| line.starts_with("slow-timeout = ")))
        .ok_or(format!("no slow-timeout for {named} in .config/nextest.toml"))?;
    let period = number_after(limit, "period = \"").filter(|n| limit.contains(&format!("period = \"{n}s\"")));
    let period = period.ok_or(format!("no slow-timeout with a period in seconds: {limit}"))?;
    Ok(number_after(limit, "terminate-after = ").map(|periods| period * periods))
}

/// After how many seconds the step that runs the tests of xtask on a Mac is stopped, as the text of `mac.yml` has it.
fn limit_on_a_mac(mac: &str) -> Result<u64, String> {
    let step = mac.split("\n      - ").find(|step| step.starts_with("name: The tests of xtask\n"));
    let minutes = step.and_then(|step| number_after(step, "\n        timeout-minutes: "));
    Ok(60 * minutes.ok_or("mac.yml: \"The tests of xtask\" has no limit in minutes")?)
}

/// The number that stands right after `words`.
fn number_after(text: &str, words: &str) -> Option<u64> {
    let (_, rest) = text.split_once(words)?;
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// What a Mac leaves out is there to be left out, and Linux leaves out nothing.
#[test]
fn only_a_mac_leaves_out_a_test_and_only_one_that_is_there() {
    for (test, why) in LINUX_ONLY {
        assert!(DIRS.iter().any(|dir| file(&format!("{dir}/{test}")).is_file()), "{test} is gone");
        assert_eq!(left_out_on_a_mac(test, why), cfg!(target_os = "macos"));
    }
    let root = temp_dir("linux-only");
    std::fs::write(root.join("tools/lib/warm_test.sh"), "exit 1\n").unwrap();
    assert_eq!(shape(&root).len(), usize::from(!cfg!(target_os = "macos")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn catches_a_syntax_error_in_tools_lib() {
    let root = temp_dir("syntax");
    std::fs::write(root.join("tools/lib/broken.sh"), "if true\n  echo hi\n").unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("bash -n failed"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn catches_a_failing_tools_lib_test_script() {
    let root = temp_dir("failing-test");
    std::fs::write(root.join("tools/lib/ok.sh"), "echo ok\n").unwrap();
    std::fs::write(
        root.join("tools/lib/ok_test.sh"),
        "#!/usr/bin/env bash\necho 'deliberate failure' >&2\nexit 1\n",
    )
    .unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("ok_test.sh"), "{found:?}");
    assert!(found[0].contains("deliberate failure") || found[0].contains("exited"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The line that made `stack.sh` stop with `pid: unbound variable`, on a machine where bash named no job.
#[test]
fn only_stack_sh_waits_for_whichever_job_ends_next() {
    let root = temp_dir("wait-n");
    let line = r#"wait -n -p pid "${!job[@]}"; status=$?"#;
    std::fs::create_dir_all(root.join("tools/walk")).unwrap();
    std::fs::write(root.join("tools/factory/stack.sh"), format!("{line}\n")).unwrap();
    std::fs::write(
        root.join("tools/walk/named.sh"),
        format!("# Not `{line}`\nwait \"$pid\" # nor wait -n\nwait\n"),
    )
    .unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());

    std::fs::write(root.join("tools/walk/any.sh"), format!("true\n  {line}\n")).unwrap();
    std::fs::write(root.join("tools/top.sh"), "sleep 1 & wait -p pid -fn || exit\n").unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("tools/top.sh:1: `wait -n`"), "{found:?}");
    assert!(found[1].starts_with("tools/walk/any.sh:2: `wait -n`"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The first line is `server.sh`'s own (#1267): it gave up on an agent that ran, and CI on `main` was red.
#[test]
fn refuses_an_empty_command_line_as_the_sign_that_a_process_has_ended() {
    let root = temp_dir("no-command-line");
    let taken_for_ended = [
        r#"ended() { [ -z "$(tr -d '\0' 2>/dev/null <"/proc/$(cat "$E/agent-$NAME.pid")/cmdline")" ]; }"#,
        r#"while [[ -n $(cat "/proc/$pid/environ") ]]; do sleep 1; done"#,
        r#"test ! -n "$(cat /proc/$pid/cmdline)" && exit"#,
    ];
    let told_apart = [
        r#"ended() { [ ! -e "/proc/$1" ] || [ "$(cut -d' ' -f3 "/proc/$1/stat" 2>/dev/null)" = Z ]; }"#,
        r#"until grep -qa ^app "/proc/$!/cmdline"; do sleep 0.02; done"#,
        r#"[ -z "$pid" ] || tr '\0' ' ' <"/proc/$pid/cmdline""#,
        r#"[ -z "$(pgrep -f x)" ] || tr '\0' ' ' <"/proc/$pid/cmdline""#,
        r#"[ -n "$(pgrep -f x)" ] && tr '\0' ' ' <"/proc/$pid/cmdline""#,
        r#"if [ -n "$(pgrep -f x)" ]; then tr '\0' ' ' <"/proc/$pid/environ"; fi"#,
        r#"# [ -z "$(cat "/proc/$pid/cmdline")" ]"#,
    ];
    std::fs::create_dir_all(root.join("tools/e2e")).unwrap();
    std::fs::write(root.join("tools/e2e/told.sh"), told_apart.join("\n")).unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());

    std::fs::write(root.join("tools/e2e/taken.sh"), taken_for_ended.join("\n")).unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), taken_for_ended.len(), "{found:?}");
    for (number, problem) in found.iter().enumerate() {
        let start = format!("tools/e2e/taken.sh:{}: a process that runs", number + 1);
        assert!(problem.starts_with(&start), "{problem}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The first is how eight scripts looked for their own processes, the second `promoted.sh`'s (#1415): a program started for
/// every process of the machine, which took a test past its 60 seconds (#1406).
#[test]
fn refuses_a_readlink_for_the_folder_of_each_process() {
    let root = temp_dir("folder-of-each");
    let one_for_each = [
        r#"case "$(readlink "/proc/$pid/cwd" 2> /dev/null)" in "$D"/*) kill "$pid" 2> /dev/null || true ;; esac"#,
        r#"case "$(readlink "$proc/cwd")" in "$W"/[ab]/builds/*) kill "${proc#/proc/}" 2>/dev/null ;; esac"#,
        r#"at=$(readlink -f /proc/${pid}/cwd)"#,
    ];
    let others = [
        r#"ROOT=$(dirname "$(readlink -f "$0")")"#,
        r#"basename "$(dirname "$(readlink "/proc/$pid/exe")")""#,
        r#"readlink "$link"; ls "$folder/cwd""#,
        r#"(cd /proc && find "${pids[@]/%//cwd}" -maxdepth 0 -printf '%h %l\n')"#,
        r#"# readlink "/proc/$pid/cwd""#,
    ];
    std::fs::create_dir_all(root.join("tools/e2e")).unwrap();
    std::fs::write(root.join("tools/e2e/others.sh"), others.join("\n")).unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());

    std::fs::write(root.join("tools/e2e/each.sh"), one_for_each.join("\n")).unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), one_for_each.len(), "{found:?}");
    for (number, problem) in found.iter().enumerate() {
        let start = format!("tools/e2e/each.sh:{}: a `readlink` for each process", number + 1);
        assert!(problem.starts_with(&start), "{problem}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The first line is `main-runs_test.sh`'s own (#981): green on Linux, and red on the Mac after `gates` was green.
#[test]
fn refuses_braces_an_old_bash_takes_apart() {
    let root = temp_dir("old-bash");
    let split = [
        r#"[ "$(walked "{$all,\"26\":[{\"id\":260,\"expired\":true}]}")" = 250 ] || fail "a walk was taken""#,
        r#"echo "$(f "z{a, b}")""#,
        r#"echo "$(f "\"{1..3}")""#,
    ];
    let whole = [
        r#"[ "$(walked "$gone")" = 250 ] || fail "{a,b}""#,
        r#"gone="{$all,\"26\":[]}"; kept="$(f "{$all,b}")""#,
        r#"[ -z "$(walked '{"29":[{"id":290}],"24":[]}')" ]"#,
        r#"echo "$(f "{$a}" "${b:-c,d}")" $(f "{a,b}")"#,
        r#"# echo "$(f "{a,b}")""#,
    ];
    std::fs::write(root.join("tools/lib/whole.sh"), whole.join("\n")).unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());

    std::fs::write(root.join("tools/factory/split.sh"), split.join("\n")).unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), split.len(), "{found:?}");
    for (number, problem) in found.iter().enumerate() {
        assert!(
            problem.starts_with(&format!("tools/factory/split.sh:{}: bash 3.2", number + 1)),
            "{found:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_passing_tools_lib_test_script_is_silent() {
    let root = temp_dir("passing-test");
    std::fs::write(root.join("tools/lib/helper.sh"), "true\n").unwrap();
    std::fs::write(root.join("tools/lib/helper_test.sh"), "#!/usr/bin/env bash\nexit 0\n").unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn catches_a_failing_test_of_a_factory_script() {
    let root = temp_dir("factory-test");
    std::fs::write(root.join("tools/factory/ok_test.py"), "print('fine')\n").unwrap();
    std::fs::write(root.join("tools/factory/bad_test.py"), "raise SystemExit('deliberate failure')\n")
        .unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("bad_test.py") && found[0].contains("deliberate failure"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `usage_test.py`, started by the commit hook, wrote to the index of the commit being made, and `release_test.py`, which
/// waited for git's English words, failed where git speaks Swedish.
#[test]
fn a_script_test_gets_what_is_named_and_nothing_else_of_its_caller() {
    // No test may set a variable of its own process, so this one starts itself again as the caller.
    if let Some(root) = std::env::var_os("WEFT_MADE_UP") {
        assert_eq!(shape(Path::new(&root)), Vec::<String>::new());
        return;
    }
    for (tmpdir, named) in [(true, "HOME LC_ALL PATH TMPDIR"), (false, "HOME LC_ALL PATH")] {
        let root = temp_dir("caller");
        // The names left out are those bash sets itself.
        let script = format!(
            "got=$(compgen -e | grep -vxE 'PWD|OLDPWD|SHLVL|_' | LC_ALL=C sort | xargs)\n\
             echo \"it got: $got\"\n[ \"$got\" = '{named}' ] && [ \"$LC_ALL\" = C ]\n"
        );
        std::fs::write(root.join("tools/lib/sees_test.sh"), script).unwrap();
        let name = "tools_lib::tests::a_script_test_gets_what_is_named_and_nothing_else_of_its_caller";
        let mut caller = Command::new(std::env::current_exe().unwrap());
        caller.args(["--exact", name]).env("WEFT_MADE_UP", &root).env("LANG", "sv_SE.UTF-8");
        caller.env("GIT_INDEX_FILE", root.join("index")).env("HOME", &root).env_remove("TMPDIR");
        if tmpdir {
            caller.env("TMPDIR", &root);
        }
        let ran = caller.output().unwrap();
        let said = String::from_utf8_lossy(&ran.stdout).into_owned() + &String::from_utf8_lossy(&ran.stderr);
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn a_failing_script_test_says_how_to_run_it_the_same_way_by_hand() {
    let root = temp_dir("by-hand");
    std::fs::write(root.join("tools/factory/bad_test.py"), "import sys\nsys.exit(f'as {sys.argv}')\n")
        .unwrap();
    let found = shape(&root).concat();
    let by_hand = found.lines().map(str::trim).find(|line| line.starts_with("env -i ")).expect(&found);
    assert!(by_hand.starts_with("env -i PATH=\"$PATH\" "), "{by_hand}");
    assert!(by_hand.ends_with(" LC_ALL=C python3 -B tools/factory/bad_test.py"), "{by_hand}");
    let mut shell = program("bash");
    let ran = shell.args(["-c", by_hand]).current_dir(&root).output().unwrap();
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(said.starts_with("as [") && found.contains(said.trim()), "{said}\n{found}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A Mac's run was stopped by its limit after four and a half minutes in which the check said nothing (#1112).
#[test]
fn says_which_test_took_long_and_which_still_runs() {
    let root = temp_dir("times");
    std::fs::write(root.join("tools/lib/helper.sh"), "true\n").unwrap();
    std::fs::write(root.join("tools/lib/quick_test.sh"), "exit 0\n").unwrap();
    // It ends once it was said to be still running.
    let waits = "for _ in $(seq 600); do [ -e said ] && exit; sleep 0.05; done; exit 1\n";
    std::fs::write(root.join("tools/factory/waits_test.sh"), waits).unwrap();
    let said_at = |slow: Duration| {
        let _ = std::fs::remove_file(root.join("said"));
        let said = std::cell::RefCell::new(Vec::new());
        let found = run_tests(&root, &Pace { slow, every: Duration::from_millis(50) }, &|line| {
            if line.contains("still running") && line.contains("tools/factory/waits_test.sh") {
                std::fs::write(root.join("said"), "").unwrap();
            }
            said.borrow_mut().push(line.to_owned());
        });
        assert_eq!(found, Vec::<String>::new());
        let (still, ended): (Vec<_>, Vec<_>) =
            said.into_inner().into_iter().partition(|line| line.contains("still running"));
        assert!(!still.is_empty(), "nothing of what still ran");
        ended
    };
    let mut every = said_at(Duration::ZERO);
    every.sort();
    assert_eq!(every.len(), 2, "each test, and not the helper: {every:?}");
    assert!(every[0].starts_with("tools/factory/waits_test.sh took "), "{every:?}");
    assert!(every[1].starts_with("tools/lib/quick_test.sh took ") && every[1].ends_with(" s"), "{every:?}");
    assert_eq!(said_at(Duration::MAX), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_tests_run_side_by_side() {
    let root = temp_dir("side-by-side");
    // Each waits for the other to begin.
    for (name, other) in [("a", "b"), ("b", "a")] {
        let test = format!(
            "cd \"$(dirname \"$0\")\"; touch {name}; for _ in $(seq 200); do [ -e {other} ] && exit; sleep 0.05; done; exit 1\n"
        );
        std::fs::write(root.join(format!("tools/lib/{name}_test.sh")), test).unwrap();
    }
    assert_eq!(shape(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}
