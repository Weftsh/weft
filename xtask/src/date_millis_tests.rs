use super::{scanned, shape};
use crate::temp_folder::TempFolder;

fn found_in(file: &str, text: &str) -> Vec<String> {
    let root = TempFolder::new("date-millis");
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    shape(&root, &[file.to_owned()])
}

/// `stack.sh` line 192 at a8a5cce2 and `server.sh` line 136 before 79942998, which made its test fail now and then.
#[test]
fn refuses_the_lines_that_took_a_time_from_it() {
    let found = found_in("tools/factory/stack.sh", "fi\nsince=$(date +%s%3N); touch \"$logs/started\"\n");
    assert_eq!(found.len(), 1, "{found:?}");
    for said in [
        "tools/factory/stack.sh:2:",
        "Ubuntu 26.04's `date` prints 7 ms as `700`",
        "`now=$(date +%s%N)`",
        "`${now%??????}`",
    ] {
        assert!(found[0].contains(said), "{said}: {found:?}");
    }
    assert_eq!(found_in("tools/e2e/server.sh", "since=$(date +%s%3N) began=$SECONDS\n").len(), 1);
}

/// The last two are `server.sh` line 144 and the stand-in of `e2e-server_test.py` line 118.
#[test]
fn takes_what_both_print_alike_and_what_only_names_it() {
    for line in [
        "since=$(date +%s%N) began=$SECONDS",
        "say() { echo \"$(date +%s.%N | cut -c1-14) $*\"; }",
        "date +%Y-%m-%d; printf '%s+%3N' x",
        "echo \"$(date +%s) + %3N\"",
        "update +%s%3N; x --date +%3N",
        "sleep 1 # not date +%s%3N",
        "# In milliseconds, and not by `%3N`: Ubuntu 26.04's date prints 7 of them as 700.",
    ] {
        assert_eq!(found_in("tools/a.sh", line), [""; 0], "{line}");
    }
    let stand_in = r#"        # Ubuntu 26.04's prints 7 milliseconds as 700, so no date +%s%3N here.
        self.program(self.tmp / "bin/date", f'case "$*" in *%3N*) echo 9999999999999 ;; *) exec {shutil.which("date")} "$@" ;; esac')
"#;
    assert_eq!(found_in("tools/lib/e2e-server_test.py", stand_in), [""; 0]);
    // The second backtick ends the command that the first one starts.
    assert_eq!(found_in("docs/e2e/74-edge-mode.md", "Run `date +%s%N`, not `+%3N`."), [""; 0]);
}

#[test]
fn refuses_every_way_to_write_it() {
    for line in [
        "date +%s%6N",
        "date +%s.%03N",
        "date +%-3N",
        "date -u +%s%3N",
        "date -u -d '1 day ago; x' +%s%3N",
        "date '+%F %T.%3N'",
        "x=\"$(date \"+%F %T.%3N\")\"",
        "/usr/bin/date +%s%3N",
        "bash -c \"date +%s%3N\"",
        "x=`date +%s%3N`",
        "date \\\n  +%s%3N",
        // The review of #1311: a substitution among the words does not end the command.
        "date -d @$((ms/1000)) +%T.%3N",
        "date -d @$(cat f) +%3N",
        "date -d @`cat f` +%3N",
        "date -f <(cat f) +%3N",
        "x=`date +%s`; date -d @`cat f` +%3N",
    ] {
        assert_eq!(found_in("tools/a.sh", line).len(), 1, "{line}");
    }
    assert_eq!(found_in("tools/a.sh", "a=$(date +%3N) b=$(date +%6N)").len(), 2);
}

#[test]
fn reads_scripts_steps_flows_and_the_shell_in_tests() {
    let step = "jobs:\n  a:\n    steps:\n      - run: date +%s%3N\n      - run: |\n          date +%s%3N\n";
    assert_eq!(found_in(".github/workflows/heavy.yml", step).len(), 2);
    assert_eq!(
        found_in(".github/actions/walk/action.yml", "runs:\n  steps:\n    - run: date +%3N\n").len(),
        1
    );
    assert_eq!(found_in("docs/e2e/74-edge-mode.md", "# 74. Note the time (`date +%s%3N`)").len(), 1);
    // `stack_test.py` line 44 at a8a5cce2.
    let stand_in = r#"\\"last_seen\\":$(cat "$FAKE/last-call" 2>/dev/null || date +%s%3N)}]" ;; esac""","#;
    assert_eq!(found_in("tools/factory/stack_test.py", stand_in).len(), 1);
    for file in ["docs/working/known-fixes.md", "tools/lib/edge_requests.py", "xtask/src/date_millis.rs"] {
        assert!(!scanned(file), "{file}");
    }
}
