use super::{
    bash_in_the_callers_language, git_in_the_callers_repository, in_the_callers_language, program, shape,
};
use crate::only_tests_build::TestFiles;
use crate::scan::{Strings, at_the_edges};
use crate::temp_folder::TempFolder;

/// As it stood in `workflows_gh_tests.rs`: a caller's language that is not installed turned its test red (#861).
const SEEN: &str = r#"    let out = Command::new("bash")"#;

/// As it stood in `install_apt_tests.rs`, where four tests turned red the same way (#868).
const SEEN_IN_A_CRATE: &str = r#"    let out = Command::new("bash")"#;

/// As it stood in `upstream()` of the git adapter: with `GIT_DIR` set, its commit landed on the caller's branch (#1533).
const SEEN_OF_GIT: &str = r#"        let run = |args: &[&str], at: &Path| {
            let ok = Command::new("git").args(args).current_dir(at).output().unwrap();
            assert!(ok.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ok.stderr));
            String::from_utf8_lossy(&ok.stdout).trim().to_owned()
        };"#;

/// `file` as one that only tests build, but for those the tests below take for what ships.
fn built_by_tests(file: &str) -> TestFiles {
    let of_tests = ["_tests.rs", "/tests.rs", "_sandbox.rs"].iter().any(|end| file.ends_with(end))
        || file.contains("/tests/")
        || file.starts_with("crates/features/");
    if of_tests { TestFiles::these(&[file]) } else { TestFiles::these(&[]) }
}

#[test]
fn refuses_a_program_started_by_name_with_the_callers_language() {
    assert_eq!(in_the_callers_language(SEEN), [(1, "bash")]);
    for (line, name) in [
        (r#"let ran = std::process::Command::new("sh").arg(script).output();"#, "sh"),
        (r#"let ran = Command::new("node").arg("--test").output();"#, "node"),
        (
            r#"let done = Command::new("git").args(who).args(args).current_dir(&dir).output().unwrap();"#,
            "git",
        ),
    ] {
        assert_eq!(in_the_callers_language(&format!("\n\n{line}\n")), [(3, name)], "{line}");
    }
}

#[test]
fn passes_the_helper_another_program_and_the_same_words_in_a_comment_or_a_string() {
    for line in [
        r#"let out = program("bash").args(["-c", script]).output();"#,
        r#"let out = Command::new("python3").args(["-c", "bash"]).output();"#,
        r#"// let out = Command::new("bash")"#,
        r##"const SEEN: &str = r#"Command::new("bash")"#;"##,
        r#"const SEEN: &str = "Command::new(\"bash\")";"#,
    ] {
        assert_eq!(in_the_callers_language(line), [], "{line}");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    at_the_edges(SEEN, Strings::Skipped, |text| !in_the_callers_language(text).is_empty());
}

#[test]
fn refuses_a_crates_bash_whose_language_is_not_the_first_thing_it_is_given() {
    assert_eq!(bash_in_the_callers_language(SEEN_IN_A_CRATE), [1]);
    for line in [
        r#"let out = Command::new("bash").arg("-c").output();"#,
        r#"let mut bash = std::process::Command::new("bash"); bash.arg("-c");"#,
        r#"let out = Command::new("bash").env("LC_ALL", language).output();"#,
        r#"let out = Command::new("bash").output(); // .env("LC_ALL", "C")"#,
        r#"let out = Command::new("bash").arg(".env(\"LC_ALL\", \"C\")").output();"#,
    ] {
        assert_eq!(bash_in_the_callers_language(&format!("\n\n{line}\n")), [3], "{line}");
    }
    let second = "Command::new(\"bash\").env(\"LC_ALL\", \"C\");\nCommand::new(\"bash\").output();";
    assert_eq!(bash_in_the_callers_language(second), [2]);
}

#[test]
fn passes_a_crates_bash_given_a_language_that_is_there() {
    for line in [
        r#"let out = Command::new("bash").env("LC_ALL", "C").arg("-c").output();"#,
        "let out = Command::new(\"bash\")\n    // Why.\n    .env(\"LC_ALL\", \"C\")\n    .output();",
        "let mut bash = Command::new(\"bash\");\n    bash.env(\"LC_ALL\", \"C\").arg(\"-c\");",
        "let mut bash = Command::new(\"bash\");\n    bash\n        .env(\"LC_ALL\", \"C\");",
        r#"let out = Command::new("sh").arg("-c").output();"#,
        r#"// let out = Command::new("bash")"#,
        r##"const SEEN: &str = r#"Command::new("bash")"#;"##,
    ] {
        assert!(bash_in_the_callers_language(line).is_empty(), "{line}");
    }
    at_the_edges(SEEN_IN_A_CRATE, Strings::Skipped, |text| !bash_in_the_callers_language(text).is_empty());
}

#[test]
fn names_the_file_the_line_and_the_helper_and_reads_only_what_is_for_tests() {
    let root = std::env::temp_dir().join(format!("weft-xtask-test-programs-{}", std::process::id()));
    std::fs::create_dir_all(root.join("xtask/src/security")).unwrap();
    let of = |file: &str| {
        std::fs::write(root.join(file), format!("fn a() {{\n{SEEN};\n}}\n")).unwrap();
        shape(&root, &[file.to_owned()], &built_by_tests(file))
    };
    for file in
        ["xtask/src/x_tests.rs", "xtask/src/security/x_tests.rs", "xtask/src/deploy_scripts_sandbox.rs"]
    {
        let found = of(file);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:2: starts `bash`")), "{found:?}");
        assert!(found[0].contains("`crate::test_programs::program(\"bash\")`"), "{found:?}");
    }
    assert_eq!(of("xtask/src/deploy_scripts.rs"), Vec::<String>::new());
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn names_the_file_and_the_line_of_a_crates_test_and_leaves_what_the_product_starts() {
    let root = std::env::temp_dir().join(format!("weft-xtask-crate-programs-{}", std::process::id()));
    let of = |file: &str| {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), format!("fn a() {{\n{SEEN_IN_A_CRATE};\n}}\n")).unwrap();
        shape(&root, &[file.to_owned()], &built_by_tests(file))
    };
    for file in [
        "crates/application/src/install_apt_tests.rs",
        "bins/agent/src/screenshot_tests.rs",
        "crates/adapters/ssh/src/tests.rs",
        "crates/adapters/ssh/tests/real.rs",
    ] {
        let found = of(file);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:2: starts `bash`")), "{found:?}");
        assert!(found[0].contains("`.env(\"LC_ALL\", \"C\")`"), "{found:?}");
    }
    for file in ["bins/agent/src/screenshot.rs", "crates/application/src/install.rs"] {
        assert_eq!(of(file), Vec::<String>::new());
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_helper_gives_a_program_a_language_that_is_there() {
    let ran = program("bash").args(["-c", "echo \"$LC_ALL\""]).output().unwrap();
    assert_eq!((ran.stdout.as_slice(), ran.stderr.as_slice()), (b"C\n".as_slice(), b"".as_slice()));
}

/// `tools/e2e/repos.sh` commits, and with a caller who signs commits its test failed whenever the signer did (#1557).
#[test]
fn the_helper_gives_a_program_none_of_the_callers_settings_for_git() {
    let say = "echo \"$GIT_CONFIG_GLOBAL $GIT_CONFIG_SYSTEM\"; git config --global --list; git config --system --list";
    let ran = program("bash").args(["-c", say]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "/dev/null /dev/null\n");
}

#[test]
fn refuses_git_in_a_crates_test_code_and_leaves_the_two_places_the_product_starts_it() {
    let root = TempFolder::new("crate-git");
    let of = |file: &str, text: &str| {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), text).unwrap();
        shape(&root, &[file.to_owned()], &built_by_tests(file))
    };
    let whole = format!("fn a() {{\n{SEEN_OF_GIT}\n}}\n");
    for file in [
        "crates/adapters/git/src/http_tests.rs",
        "crates/adapters/ssh/src/tests.rs",
        "bins/cli/tests/real.rs",
        "crates/features/src/steps/local_dev.rs",
    ] {
        let found = of(file, &whole);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:3: starts `git`")), "{found:?}");
        assert!(found[0].contains("`weft_testkit::git(folder)`"), "{found:?}");
    }
    let below =
        format!("{whole}\n#[cfg(test)]\nmod tests {{\n    fn upstream() {{\n{SEEN_OF_GIT}\n    }}\n}}\n");
    for file in ["crates/adapters/git/src/lib.rs", "bins/cli/src/git.rs"] {
        assert_eq!(of(file, &whole), Vec::<String>::new());
        let found = of(file, &below);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:13: starts `git`")), "{found:?}");
        assert!(found[0].contains("`weft_testkit::git(folder)`"), "{found:?}");
    }
    let helped = SEEN_OF_GIT.replace("Command::new(\"git\")", "weft_testkit::git(at)");
    assert_eq!(of("crates/adapters/git/src/http_tests.rs", &helped), Vec::<String>::new());
}

/// As it stood in `git` of the CLI: with `GIT_DIR` set, `weft link` asked the repository it names (#1548).
const SEEN_IN_WHAT_SHIPS: &str = r#"pub(crate) fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(folder);"#;

#[test]
fn refuses_git_anywhere_else_in_what_the_product_ships() {
    let root = TempFolder::new("shipped-git");
    let of = |file: &str, text: &str| {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), text).unwrap();
        shape(&root, &[file.to_owned()], &built_by_tests(file))
    };
    let ships = format!("{SEEN_IN_WHAT_SHIPS}\n}}\n");
    for file in ["bins/cli/src/link.rs", "bins/agent/src/git.rs", "crates/adapters/git/src/http.rs"] {
        let found = of(file, &ships);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:2: starts `git`")), "{found:?}");
        assert!(found[0].contains("`bins/cli/src/git.rs`"), "{found:?}");
        assert!(!found[0].contains("weft_testkit"), "{found:?}");
    }
}

#[test]
fn refuses_git_in_the_inline_tests_of_xtask_and_leaves_its_gates() {
    let root = TempFolder::new("xtask-git");
    std::fs::create_dir_all(root.join("xtask/src")).unwrap();
    let of = |file: &str, text: &str| {
        std::fs::write(root.join(file), text).unwrap();
        shape(&root, &[file.to_owned()], &built_by_tests(file))
    };
    let whole = format!("fn a() {{\n{SEEN_OF_GIT}\n}}\n");
    let below = format!("{whole}\n#[cfg(test)]\nmod tests {{\n    fn b() {{\n{SEEN_OF_GIT}\n    }}\n}}\n");
    assert_eq!(of("xtask/src/gates.rs", &whole), Vec::<String>::new());
    for (file, text, line) in [("xtask/src/gates.rs", &below, 13), ("xtask/src/x_tests.rs", &whole, 3)] {
        let found = of(file, text);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:{line}: starts `git`")), "{found:?}");
        assert!(found[0].contains("`crate::test_programs::program(\"git\")`"), "{found:?}");
    }
}

/// Files whose own name says nothing of tests: `bash` passed in them, and `git` was told the way for what ships.
#[test]
fn holds_every_file_that_only_tests_build_to_what_a_test_is_held_to() {
    let root = TempFolder::new("programs-everywhere");
    let git = r#"    let out = Command::new("git").arg("init").output();"#;
    for (names, module, file) in [
        (
            "crates/adapters/postgres/src/lib.rs",
            "tests_marketplace_password",
            "crates/adapters/postgres/src/tests_marketplace_password.rs",
        ),
        ("crates/adapters/s3/src/lib.rs", "stand_in", "crates/adapters/s3/src/stand_in.rs"),
        ("bins/control-plane/src/main.rs", "fixtures", "bins/control-plane/src/fixtures.rs"),
    ] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(names), format!("#[cfg(test)]\nmod {module};\n")).unwrap();
        std::fs::write(root.join(file), format!("fn a() {{\n{SEEN_IN_A_CRATE}.output();\n{git}\n}}\n"))
            .unwrap();
        let files = [names, file].map(str::to_owned);
        let found = shape(&root, &files, &TestFiles::of(&root, &files).unwrap());
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].starts_with(&format!("{file}:3: starts `git`")), "{found:?}");
        assert!(found[0].contains("`weft_testkit::git(folder)`"), "{found:?}");
        assert!(found[1].starts_with(&format!("{file}:2: starts `bash`")), "{found:?}");
    }
}

#[test]
fn is_asked_the_hard_cases_of_git_in_a_crate() {
    let seen = |text: &str| !git_in_the_callers_repository("crates/x/src/x_tests.rs", text, true).is_empty();
    at_the_edges(SEEN_OF_GIT, Strings::Skipped, seen);
}

/// Set in the copy of the next test that it starts with git's variables naming another repository.
const AGAIN: &str = "WEFT_XTASK_GIT_OF_A_CALLER";

#[test]
fn what_the_helper_starts_leaves_the_repository_its_callers_variables_name_alone() {
    let printed = |folder: &TempFolder, name: &str, args: &[&str]| {
        let ran = program(name).args(args).current_dir(folder).output().unwrap();
        assert!(ran.status.success(), "{name} {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
        String::from_utf8_lossy(&ran.stdout).into_owned()
    };
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
    let commits = |folder: &TempFolder| {
        std::fs::write(folder.join(folder.file_name().unwrap()), "").unwrap();
        printed(folder, "git", &["init", "-q"]);
        printed(folder, "git", &["add", "."]);
        printed(folder, "git", &[&who[..], &["commit", "-qm", "one"]].concat());
    };
    if std::env::var_os(AGAIN).is_some() {
        commits(&TempFolder::new("git-own"));
        let script = format!("git init -q && echo a >a && git add . && git {} commit -qm two", who.join(" "));
        for shell in ["bash", "sh"] {
            printed(&TempFolder::new("git-of-a-shell"), shell, &["-c", &script]);
        }
        return;
    }
    let callers = TempFolder::new("git-callers");
    commits(&callers);
    let state = || {
        ["log --all --format=%H", "ls-files --stage"]
            .map(|asked| printed(&callers, "git", &asked.split(' ').collect::<Vec<_>>()))
    };
    let before = state();
    let name =
        "test_programs::tests::what_the_helper_starts_leaves_the_repository_its_callers_variables_name_alone";
    let ran = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture", name])
        .envs([("GIT_DIR", callers.join(".git")), ("GIT_INDEX_FILE", callers.join(".git/index"))])
        .env(AGAIN, "1")
        .output()
        .unwrap();
    let said = [ran.stdout, ran.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    assert_eq!(state(), before, "the caller's repository was written to: {said}");
    assert!(ran.status.success() && said.contains(" 1 passed"), "{said}");
}
