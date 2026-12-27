use super::super::tests::{refused, root};
use super::*;
use crate::temp_folder::TempFolder;

/// A test at `file` that holds `text`, in a folder where only that is.
fn holding(file: &str, text: &str) -> TempFolder {
    let root = TempFolder::new("script");
    std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
    std::fs::write(root.join(file), text).unwrap();
    root
}

/// What is said of `file` in `root` once it had its runs or `over` stopped it. The runs' folder is gone by then.
fn shaken(root: &Path, file: &str, over: &dyn Fn(Duration, bool) -> bool) -> (String, bool) {
    let dir = root.join("run");
    let ran = shake(root, file, &dir, over).unwrap();
    assert!(!dir.exists(), "the runs' folder is left");
    judge(file, ran)
}

#[test]
fn takes_one_file_and_nothing_beside_it() {
    let file = "tools/lib/try-release_test.sh";
    for args in [
        &["--script"][..],
        &["--script", "--base"],
        &["--script", file, "--script", file],
        &["--script", file, "--base", "main"],
        &["--test", "a", "--script", file],
        &["--scenario", "a.feature:1", "--script", file],
        &["--dashboard", "--script", file],
        &["--script", file, "--dashboard"],
    ] {
        assert_eq!(refused(args), USAGE, "{args:?}");
    }
    assert!(USAGE.contains("`--script <file>`"));
}

#[test]
fn refuses_a_file_that_is_no_such_test_and_says_which_are() {
    for (file, why) in [
        ("tools/lib/try-release.sh", "is no test that"),
        ("tools/walk/browser.test.mjs", "is no test that"),
        (crate::tlc::DROP_RULES_TEST, "is no test that"),
        ("tools/lib/not-there_test.sh", "is no file of"),
        ("tools/walk/../walk/browser.test.mjs", "is no file of"),
        ("tools/lib", "is no file of"),
    ] {
        let said = refused(&["--script", file]);
        assert!(said.starts_with(&format!("{file} {why}")), "{said}");
        assert!(said.contains("a `_test.sh` or `_test.py` in tools/lib/ or tools/factory/, or a"), "{said}");
    }
    for file in
        ["tools/lib/try-release_test.sh", "tools/factory/stack_test.py", "tools/walk/transcript.test.mjs"]
    {
        refuse_any_other(root(), file).unwrap();
    }
}

#[test]
fn runs_a_script_ten_times_and_tells_how_often_it_failed_and_what_it_said_first() {
    let file = "tools/lib/some_test.sh";
    // It fails in its third run and its fifth, and in any whose temporary folder is not new.
    // The sum takes away the spaces a Mac's `wc` puts before its number.
    let text = "echo >>runs; run=$(($(wc -l <runs)))\n[ -z \"$(ls -A \"$TMPDIR\")\" ] || exit 1\ntouch \"$TMPDIR/used\"\n\
                [ $run = 3 ] || [ $run = 5 ] || exit 0\nseq 100; echo \"run $run\" >&2; exit 1\n";
    let root = holding(file, text);
    let (said, passed) = shaken(&root, file, &|_, _| false);
    assert!(!passed);
    let begins = format!(
        "1 file ran, 10 times each\n\n{file} failed in 2 of its 10 runs. The first time it said:\n62\n63\n"
    );
    assert!(said.starts_with(&begins), "{said}");
    assert!(
        said.contains("\n100\nrun 3\n\nWait for what the script itself says, not for a time, or"),
        "{said}"
    );
    let ends = format!(" A wider limit is not a fix. To run one again:\n  cargo xtask shake --script {file}");
    assert!(said.ends_with(&ends), "{said}");
}

#[test]
fn passes_a_file_that_failed_in_none_of_its_runs() {
    for (file, text) in [
        ("tools/factory/fine_test.py", "print('fine')\n"),
        ("tools/fine.test.mjs", "import test from \"node:test\";\ntest(\"holds\", () => {});\n"),
    ] {
        let said = shaken(&holding(file, text), file, &|_, _| false);
        assert_eq!(said, ("1 file ran, 10 times each\nnone failed".to_owned(), true), "{file}");
    }
}

/// Once a run came to its end, the next is stopped, and counts for nothing.
#[test]
fn stops_when_it_is_told_to_and_counts_only_the_runs_that_ended() {
    let file = "tools/lib/some_test.sh";
    let (said, passed) = shaken(&holding(file, "[ ! -e ran ] || sleep 600; >ran\n"), file, &|_, any| any);
    assert!(passed, "{said}");
    assert!(said.starts_with("1 file ran, 1 times each; stopped at "), "{said}");
    assert!(said.ends_with("\nfewer than 5 runs say little: run it again for more\nnone failed"), "{said}");
}

/// Its own process, that of a program it started in another session, and the folder of both.
#[cfg(target_os = "linux")]
#[test]
fn ends_all_that_a_stopped_script_had_started_and_calls_it_not_tried() {
    let file = "tools/lib/some_test.sh";
    let text = "setsid sh -c 'echo $$ >id; mv id started; exec sleep 600' &\nwait\n";
    let root = holding(file, text);
    let (said, passed) = shaken(&root, file, &|_, _| root.join("started").exists());
    assert!(passed && said.ends_with(&format!("\nnot tried, as it never got to its end: {file}")), "{said}");
    let id = std::fs::read_to_string(root.join("started")).unwrap();
    // One that has ended has no environment, though its parent may not have asked for it yet.
    let left = std::fs::read(format!("/proc/{}/environ", id.trim())).unwrap_or_default();
    assert_eq!(String::from_utf8_lossy(&left), "", "{id} still runs");
}

#[cfg(target_os = "linux")]
#[test]
fn a_stopped_file_of_nodes_has_failed_when_node_had_named_a_case_that_did() {
    let file = "tools/some.test.mjs";
    let waits = "test(\"waits\", () => new Promise((done) => setTimeout(done, 600_000)));\n";
    for (first, fails) in [("throw new Error(\"no\");", true), ("", false)] {
        let text =
            format!("import test from \"node:test\";\ntest(\"comes first\", () => {{ {first} }});\n{waits}");
        let root = holding(file, &text);
        let log = root.join("run/log");
        let named = || std::fs::read_to_string(&log).is_ok_and(|said| said.contains("comes first ("));
        let (said, passed) = shaken(&root, file, &|_, _| named());
        assert_eq!(passed, !fails, "{said}");
        let why =
            if fails { "failed in 1 of its 1 runs. The first time it said:\n✖ comes" } else { "not tried" };
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn knows_a_failed_case_in_nodes_report_from_what_only_looks_like_one() {
    for report in [
        "✔ one (0.1ms)\n✖ breaks (0.086856ms)",
        "▶ suite\n  ✖ inner (12ms)",
        "\u{1b}[31m✖ breaks \u{1b}[90m(0.079025ms)\u{1b}[39m\u{1b}[39m",
    ] {
        assert!(names_a_failure(report), "{report}");
    }
    for report in ["", "✔ one (0.1ms)", "✖ later (0.5ms) # TODO", "✖ what a case printed", "it took (3ms)"]
    {
        assert!(!names_a_failure(report), "{report}");
    }
}
