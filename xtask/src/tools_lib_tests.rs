// For the times of #769 alone.
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{DIRS, LINUX_ONLY, left_out_on_a_mac, shape};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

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
    assert_eq!(shape(&repo_root()), Vec::<String>::new());
}

/// What a Mac leaves out is there to be left out, and Linux leaves out nothing.
#[test]
fn only_a_mac_leaves_out_a_test_and_only_one_that_is_there() {
    for (test, why) in LINUX_ONLY {
        assert!(DIRS.iter().any(|dir| repo_root().join(dir).join(test).is_file()), "{test} is gone");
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
