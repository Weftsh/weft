use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{bash_shebang, problems, sh_invoked_script, shebang_is_bash};

fn temp_root(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xtask-workflows-sh-{label}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(dir.join("tools")).unwrap();
    std::fs::create_dir_all(dir.join(".github/workflows")).unwrap();
    dir
}

fn write_script(root: &Path, rel: &str, shebang: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, format!("{shebang}\necho ok\n")).unwrap();
}

fn workflow(run: &str) -> String {
    format!("jobs:\n  job:\n    runs-on: ubuntu-latest\n    steps:\n      - run: {run}\n")
}

fn words(line: &str) -> Vec<String> {
    super::super::commands(line).into_iter().next().unwrap_or_default()
}

#[test]
fn shebang_recognises_bash_forms() {
    for line in [
        "#!/usr/bin/env bash",
        "#!/bin/bash",
        "#!/usr/bin/bash",
        "#!/usr/bin/env -S bash",
        "#!/usr/bin/env bash -e",
        "#! /bin/bash",
    ] {
        assert!(shebang_is_bash(line), "{line}");
    }
    for line in ["#!/bin/sh", "#!/usr/bin/env sh", "#!/bin/dash", "", "echo hi"] {
        assert!(!shebang_is_bash(line), "{line}");
    }
}

#[test]
fn parses_sh_invocations() {
    for (line, want) in [
        ("sh tools/x.sh", Some("tools/x.sh")),
        ("/bin/sh tools/x.sh", Some("tools/x.sh")),
        ("sh -e tools/x.sh", Some("tools/x.sh")),
        ("sh -eu ./tools/x.sh", Some("./tools/x.sh")),
        ("sh ./tools/x.sh arg", Some("./tools/x.sh")),
        ("ENV=1 sh -e tools/x.sh", Some("tools/x.sh")),
        ("bash tools/x.sh", None),
        ("/bin/bash tools/x.sh", None),
        ("tools/x.sh", None),
    ] {
        assert_eq!(sh_invoked_script(&words(line)), want, "{line}");
    }
}

#[test]
fn parses_sh_option_arguments_and_skips_command_strings() {
    for (line, want) in [
        ("sh -o errexit tools/x.sh", Some("tools/x.sh")),
        ("sh +o errexit tools/x.sh", Some("tools/x.sh")),
        ("sh +e tools/x.sh", Some("tools/x.sh")),
        ("sh -c tools/x.sh", None),
        ("sh -ec tools/x.sh", None),
        ("sh -c './tools/x.sh'", None),
    ] {
        assert_eq!(sh_invoked_script(&words(line)), want, "{line}");
    }
}

#[test]
fn rejects_sh_of_a_bash_script() {
    let root = temp_root("bash-sh");
    write_script(&root, "tools/x.sh", "#!/usr/bin/env bash");
    for (run, why) in [
        ("sh tools/x.sh", "bare sh"),
        ("/bin/sh tools/x.sh", "/bin/sh"),
        ("sh -e tools/x.sh", "sh -e"),
        ("sh ./tools/x.sh", "sh ./path"),
    ] {
        let found = problems(&root, &workflow(run));
        assert_eq!(found.len(), 1, "{why}: {found:?}");
        assert!(found[0].1.contains("tools/x.sh"), "{why}: {found:?}");
        assert!(found[0].1.contains("bash"), "{why}: {found:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn allows_bash_and_posix_sh_scripts() {
    let root = temp_root("ok");
    write_script(&root, "tools/bashy.sh", "#!/bin/bash");
    write_script(&root, "tools/posix.sh", "#!/bin/sh");
    assert_eq!(problems(&root, &workflow("bash tools/bashy.sh")), Vec::new());
    assert_eq!(problems(&root, &workflow("/bin/bash tools/bashy.sh")), Vec::new());
    assert_eq!(problems(&root, &workflow("sh tools/posix.sh")), Vec::new());
    assert_eq!(problems(&root, &workflow("/bin/sh tools/posix.sh")), Vec::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn ignores_comments_and_missing_scripts() {
    let root = temp_root("comments");
    write_script(&root, "tools/x.sh", "#!/usr/bin/env bash");
    let commented = "jobs:\n  job:\n    steps:\n      - run: true\n      # was: sh tools/x.sh\n";
    assert_eq!(problems(&root, commented), Vec::new());
    assert_eq!(problems(&root, &workflow("sh tools/missing.sh")), Vec::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn reports_the_workflow_line_of_the_invocation() {
    let root = temp_root("line");
    write_script(&root, "tools/x.sh", "#!/bin/bash");
    let text = "jobs:\n  job:\n    steps:\n      - name: go\n        run: |\n          echo start\n          sh tools/x.sh\n          echo done\n";
    let found = problems(&root, text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 7, "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn resolves_script_under_working_directory() {
    let root = temp_root("workdir");
    write_script(&root, "tools/release/extend-sums.sh", "#!/usr/bin/env bash");
    let text = "jobs:\n  job:\n    steps:\n      - working-directory: tools/release\n        run: sh extend-sums.sh\n";
    let found = problems(&root, text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].1.contains("tools/release/extend-sums.sh"), "{found:?}");
    // A bare name with no working-directory still misses the nested script.
    assert_eq!(problems(&root, &workflow("sh extend-sums.sh")), Vec::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn line_of_starts_at_the_step_not_an_earlier_mention() {
    let root = temp_root("line-skip");
    write_script(&root, "tools/x.sh", "#!/bin/bash");
    let text = "jobs:\n  prep:\n    steps:\n      - run: echo tools/x.sh\n  job:\n    steps:\n      - name: go\n        run: sh tools/x.sh\n";
    let found = problems(&root, text);
    assert_eq!(found.len(), 1, "{found:?}");
    // Step starts on line 8; do not report the earlier echo on line 4.
    assert_eq!(found[0].0, 8, "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn bash_shebang_reads_the_file() {
    let root = temp_root("read");
    write_script(&root, "tools/a.sh", "#!/usr/bin/env -S bash");
    write_script(&root, "tools/b.sh", "#!/bin/sh");
    assert!(bash_shebang(&root.join("tools/a.sh")));
    assert!(!bash_shebang(&root.join("tools/b.sh")));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_repos_own_workflows_pass() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = root.join(".github/workflows");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.ends_with(".yml") || name.ends_with(".yaml")) {
            continue;
        }
        let text = std::fs::read_to_string(entry.path()).unwrap();
        found.extend(
            problems(&root, &text).into_iter().map(|(line, problem)| format!("{name}:{line}: {problem}")),
        );
    }
    assert_eq!(found, Vec::<String>::new(), "{found:?}");
}
