use std::sync::atomic::{AtomicUsize, Ordering};

use super::super::since;
use super::super::tests::{refused, with_script_tests};
use super::*;
use crate::changelog::repo::Repo;
use crate::own_tree::whole;
use crate::temp_folder::TempFolder;

/// A test at `file` that holds `text`, in a folder where only that is, and what one of node's is run with.
fn holding(file: &str, text: &str) -> TempFolder {
    let root = TempFolder::new("script");
    std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
    std::fs::write(root.join(file), text).unwrap();
    test_files::give_reporter(&root);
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
        // It asks `web/`'s packages which of these they run, and a change to one runs this test (`READ_BY_TESTS`).
        refuse_any_other(whole(), file).unwrap();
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

#[test]
fn takes_the_script_tests_a_change_adds_or_edits_and_none_that_main_got_since() {
    let repo = Repo::new("shake-scripts");
    with_script_tests(&repo);
    repo.write("tools/lib/gone_test.sh", "");
    repo.write("tools/lib/same_test.sh", "");
    repo.commit("Tests");
    repo.git(&["checkout", "-q", "-b", "change"]);
    for file in ["there.sh", "there_test.sh", "new_test.py"].map(|name| format!("tools/lib/{name}")) {
        repo.write(&file, "edited");
    }
    repo.write("tools/walk/browser.test.mjs", "edited");
    std::fs::remove_file(repo.dir.join("tools/lib/gone_test.sh")).unwrap();
    repo.commit("The change");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("tools/lib/same_test.sh", "edited");
    repo.commit("Main goes on");
    repo.git(&["checkout", "-q", "change"]);
    repo.write("tools/walk/new.test.mjs", "not committed yet");
    let found = among(&repo.dir, &since(&repo.dir, "main").unwrap()).unwrap();
    assert_eq!(found, ["tools/lib/new_test.py", "tools/lib/there_test.sh", "tools/walk/new.test.mjs"]);
}

/// What is said of the files with these names and texts, run side by side until `over` stops each.
fn all_of(
    files: &[(&str, &str)],
    over: &(dyn Fn(Duration, bool) -> bool + Sync),
) -> (String, bool, TempFolder) {
    let root = TempFolder::new("scripts");
    std::fs::create_dir_all(root.join("tools/lib")).unwrap();
    let names: Vec<String> = files.iter().map(|(name, _)| format!("tools/lib/{name}_test.sh")).collect();
    for (file, (_, text)) in names.iter().zip(files) {
        std::fs::write(root.join(file), text).unwrap();
    }
    std::fs::create_dir(root.join("run")).unwrap();
    // Where the first of them was to have its folder.
    if files.iter().any(|(name, _)| *name == "no-folder") {
        std::fs::write(root.join("run/0"), "").unwrap();
    }
    let (said, passed) = all(&root, &names, &root.join("run"), over);
    (said, passed, root)
}

/// Each waits for the other in its first run, so one after the other would never end.
#[test]
fn runs_the_files_side_by_side_each_in_a_folder_of_its_own() {
    let waits = |own: &str, other: &str| {
        format!(
            "[ -z \"$(ls -A \"$TMPDIR\")\" ] || exit 1\n>\"$TMPDIR/used\"; >{own}\n\
             until [ -e {other} ]; do sleep 0.01; done\n"
        )
    };
    let (said, passed, _) = all_of(&[("a", &waits("a", "b")), ("b", &waits("b", "a"))], &|_, _| false);
    let each = |name| format!("tools/lib/{name}_test.sh: 1 file ran, 10 times each\nnone failed");
    assert_eq!((said, passed), (format!("{}\n\n{}", each("a"), each("b")), true));
}

/// Its time is over from the start here: each has one run, however long, and none is started again.
#[test]
fn a_quick_file_does_not_leave_the_long_one_beside_it_untried_and_is_not_started_again() {
    let quick = ("quick", "echo >>quick\n");
    let long = ("long", "until [ -e quick ]; do sleep 0.01; done; sleep 0.2; echo >>long\n");
    let (said, passed, root) = all_of(&[quick, long], &|_, any| any);
    assert!(passed, "{said}");
    assert_eq!(said.matches(": 1 file ran, 1 times each; stopped at ").count(), 2, "{said}");
    for ran in ["quick", "long"] {
        assert_eq!(std::fs::read_to_string(root.join(ran)).unwrap(), "\n", "{ran}");
    }
}

#[test]
fn one_failed_file_is_red_whatever_the_others_did_and_one_not_tried_is_not() {
    let (fine, endless) = (("fine", "true\n"), ("endless", "exec sleep 600\n"));
    let fails = ("fails", "echo why; exit 1\n");
    for (files, red) in [(&[fine, endless][..], false), (&[endless], false), (&[fails, endless, fine], true)]
    {
        // The endless one is stopped once each of the others came to its end.
        let ended = AtomicUsize::new(0);
        let over = |_, any: bool| {
            let before = ended.fetch_add(usize::from(any), Ordering::SeqCst);
            any || before == files.len() - 1
        };
        let (said, passed, _) = all_of(files, &over);
        assert_eq!(passed, !red, "{said}");
        assert!(
            said.contains("\nnot tried, as it never got to its end: tools/lib/endless_test.sh"),
            "{said}"
        );
        let failed = "tools/lib/fails_test.sh failed in 1 of its 1 runs. The first time it said:\nwhy\n";
        assert_eq!(said.contains(failed), red, "{said}");
    }
}

#[test]
fn a_file_whose_runs_break_off_is_red_and_the_others_are_still_told_of() {
    let (said, passed, _) = all_of(&[("no-folder", "true\n"), ("fine", "true\n")], &|_, _| false);
    assert!(!passed, "{said}");
    assert!(said.starts_with("tools/lib/no-folder_test.sh: its runs broke off: "), "{said}");
    assert!(said.ends_with("tools/lib/fine_test.sh: 1 file ran, 10 times each\nnone failed"), "{said}");
}

/// Once a run came to its end, the next is stopped, and counts for nothing.
#[test]
fn stops_when_it_is_told_to_and_counts_only_the_runs_that_ended() {
    let file = "tools/lib/some_test.sh";
    let root = holding(file, "[ ! -e ran ] || { >again; exec sleep 600; }; >ran\n");
    let (said, passed) = shaken(&root, file, &|_, any| any && root.join("again").exists());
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

/// A file of node's whose first case fails with `why`, a second that is still to do, a third that prints what looks like
/// a failed one, 45 that hold, and then `last`.
fn fails_first(why: &str, last: &str) -> String {
    format!(
        "import test from \"node:test\";\ntest(\"breaks\", () => {{ throw new Error({why}); }});\n\
         test(\"later\", {{ todo: true }}, () => {{ throw new Error(\"not yet\"); }});\n\
         test(\"prints\", () => console.log(\"✖ printed\"));\n\
         for (let at = 1; at <= 45; at++) test(`holds ${{at}}`, () => {{}});\n{last}"
    )
}

/// Whether `said` names the case `breaks` alone as failed, and then the last 40 lines, of which `first` is the first.
fn names_it_ahead(said: &str, first: &str) {
    let (_, told) = said.split_once(" runs. The first time it said:\n").expect(said);
    let mut lines = told.lines();
    let named = lines.next().unwrap();
    assert!(named.starts_with("✖ breaks (") && named.ends_with("ms)"), "{said}");
    assert_eq!(lines.next(), Some(""), "{said}");
    assert!(lines.next().unwrap().trim().starts_with(first), "{said}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_stopped_file_of_nodes_names_the_case_that_failed_long_before_its_last_lines() {
    let file = "tools/some.test.mjs";
    let waits = "test(\"waits\", () => new Promise((done) => setTimeout(done, 600_000)));\n";
    let root = holding(file, &fails_first("\"no\"", waits));
    let log = root.join("run/log");
    let all_held = || std::fs::read_to_string(&log).is_ok_and(|said| said.contains("holds 45 ("));
    let (said, passed) = shaken(&root, file, &|_, _| all_held());
    assert!(!passed && said.contains(&format!("{file} failed in 1 of its 1 runs.")), "{said}");
    names_it_ahead(&said, "✔ holds 6 (");
}

#[test]
fn a_file_of_nodes_that_ended_names_the_case_whose_reason_fills_its_last_lines() {
    let file = "tools/some.test.mjs";
    let why = "Array.from({ length: 100 }, (_, at) => `line ${at}`).join(\"\\n\")";
    let (said, passed) = shaken(&holding(file, &fails_first(why, "")), file, &|_, any| any);
    assert!(!passed && said.contains(&format!("{file} failed in 1 of its 1 runs.")), "{said}");
    names_it_ahead(&said, "line ");
}

#[test]
fn knows_a_failed_case_in_nodes_report_from_what_only_looks_like_one() {
    for (report, named) in [
        ("✔ one (0.1ms)\n✖ breaks (0.086856ms)", &["✖ breaks (0.086856ms)"][..]),
        ("▶ suite\n  ✖ inner (12ms)\n✖ suite (13ms)", &["✖ inner (12ms)", "✖ suite (13ms)"]),
        ("\u{1b}[31m✖ breaks \u{1b}[90m(0.079025ms)\u{1b}[39m\u{1b}[39m", &["✖ breaks (0.079025ms)"]),
        ("✖ breaks (2ms)\n✖ failing tests:\n\n✖ breaks (2ms)", &["✖ breaks (2ms)"]),
    ] {
        assert_eq!(failed_cases(report), named, "{report}");
    }
    for report in ["", "✔ one (0.1ms)", "✖ later (0.5ms) # TODO", "✖ what a case printed", "it took (3ms)"]
    {
        assert!(failed_cases(report).is_empty(), "{report}");
    }
}

/// Only node names a failed case that way: the others are told by their last lines alone.
#[test]
fn a_script_of_another_kind_is_told_by_its_last_lines_alone() {
    let said = format!("✖ breaks (2ms)\n{}", "more\n".repeat(50));
    for file in ["tools/lib/some_test.sh", "tools/factory/some_test.py"] {
        assert_eq!(first_words(file, &said), end(&said), "{file}");
    }
}
