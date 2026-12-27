use super::*;
use crate::scan::{Strings, at_the_edges};

const TESTS: &str = "xtask/src/a_tests.rs";
/// As it stood in `factory_check_tests.rs`.
const FACTORY: &str =
    "let script = Path::new(env!(\"CARGO_MANIFEST_DIR\")).join(\"../tools/factory-check.sh\");";
/// As it stands in `workflows_supply_tests.rs`: with no `tools/` on the list, a change to the script ran no test.
const PIN: &str = "let text = include_str!(\"../../tools/pin-actions.sh\");";

/// The review of #1474 tried it: no `env!` in the file, and nothing was said.
const RUNNING: &str = "let root = std::env::var(\"CARGO_MANIFEST_DIR\").unwrap();";
const NOT_A_TEST: &str = "Code that is not a test joins the root it is given";

/// What is said of `text` in `file`, when a change below one of `list` runs the tests, and no place is left to move.
fn said(file: &str, text: &str, list: &[&str]) -> Vec<String> {
    let starts = |path: &str| path.starts_with("xtask/") || list.iter().any(|start| path.starts_with(start));
    problems(&[(file, text.to_owned())], &[], starts)
}

#[test]
fn refuses_a_tests_own_way_to_the_repository_and_names_the_helper() {
    for (text, way) in [
        (FACTORY, OWN_FOLDER),
        ("const A: &str = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../a.sh\");", OWN_FOLDER),
        ("let root = env!(\n    \"CARGO_MANIFEST_DIR\"\n);", OWN_FOLDER),
        ("let root = option_env![\"CARGO_MANIFEST_DIR\"];", OWN_FOLDER),
        ("let root = crate::workspace_root();", "workspace_root"),
        ("use crate::workspace_root;", "workspace_root"),
        ("use crate::{Result, workspace_root};\nlet root = workspace_root();", "workspace_root"),
        (RUNNING, "var(\"CARGO_MANIFEST_DIR\")"),
        ("let root = env::var_os(\"CARGO_MANIFEST_DIR\");", "var_os(\"CARGO_MANIFEST_DIR\")"),
        ("let root = var(\n    \"CARGO_MANIFEST_DIR\",\n);", "var(\"CARGO_MANIFEST_DIR\")"),
    ] {
        // What starts the tests is no excuse: the helper is what asks.
        let found = said(TESTS, text, &["tools/"]);
        let [problem] = found.as_slice() else { panic!("{text}: {found:?}") };
        assert!(problem.starts_with(&format!("{TESTS}:")) && problem.contains(way), "{problem}");
        assert!(problem.contains("`crate::own_tree::file("), "{problem}");
        assert!(problem.contains(NOT_A_TEST), "{problem}");
    }
}

#[test]
fn refuses_a_file_compiled_in_whose_change_does_not_start_the_tests() {
    let found = said(TESTS, &format!("\n{PIN}"), &[".github/"]);
    let [problem] = found.as_slice() else { panic!("{found:?}") };
    assert!(problem.starts_with(&format!("{TESTS}:2: compiles in tools/pin-actions.sh,")), "{problem}");
    assert!(problem.contains("add `(\"tools/pin-actions.sh\", \"xtask\"),` to `READ_BY_TESTS`"), "{problem}");
    assert_eq!(said(TESTS, PIN, &["tools/"]), Vec::<String>::new());
}

#[test]
fn passes_what_lies_in_xtask_and_what_only_looks_like_a_way_around() {
    for text in [
        "include_str!(\"gates.rs\")",
        "include!(concat!(env!(\"OUT_DIR\"), \"/checks.rs\"))",
        "env!(\"WEFT_XTASK_CHECKS_OF\")",
        "let workspace_root = root;\nread(workspace_root);",
        "own_workspace_root()",
        "std::env::var(\"PATH\")",
        "command.env(\"CARGO_MANIFEST_DIR\", root).env_remove(\"CARGO_MANIFEST_DIR\")",
        "my_var(\"CARGO_MANIFEST_DIR\")",
        &format!("// {FACTORY}\n/* {PIN} */\n// {RUNNING}"),
        &format!("let texts = [r#\"{FACTORY}\"#, r#\"{PIN}\"#, r#\"{RUNNING}\"#];"),
        &format!("let texts = [{FACTORY:?}, {PIN:?}, {RUNNING:?}, \"crate::workspace_root()\"];"),
    ] {
        assert_eq!(said(TESTS, text, &[]), Vec::<String>::new(), "{text}");
    }
    for (file, _) in LEFT_OUT {
        for text in [FACTORY, RUNNING] {
            assert_eq!(said(file, text, &[]), Vec::<String>::new(), "{file}");
        }
        assert_eq!(said(file, "include_str!(\"../../README.md\")", &[]).len(), 1, "{file}");
    }
}

#[test]
fn the_list_of_places_not_moved_only_gets_shorter() {
    let twice = format!("{FACTORY}\n{FACTORY}");
    let sources = [("xtask/src/factory_a.rs", twice), ("xtask/src/security/b.rs", FACTORY.to_owned())];
    let found = |factory, others| problems(&sources, &[("factory", factory), ("", others)], |_| true);
    assert_eq!(found(2, 1), Vec::<String>::new());

    let more = found(1, 1);
    let [problem] = more.as_slice() else { panic!("{more:?}") };
    assert!(problem.contains("`crate::own_tree::file("), "{problem}");
    assert!(problem.contains(NOT_A_TEST), "{problem}");
    assert!(problem.contains("there are 2: xtask/src/factory_a.rs:1, xtask/src/factory_a.rs:2"), "{problem}");

    let fewer = found(3, 1);
    assert!(
        matches!(fewer.as_slice(), [one] if one.contains("`factory`") && one.ends_with("write 2")),
        "{fewer:?}"
    );

    let none = problems(&[], &[("factory", 1)], |_| true);
    assert!(matches!(none.as_slice(), [one] if one.ends_with("take the line out")), "{none:?}");
}

/// A wrong refusal would stop every pull request. `cargo xtask check` takes this look at every change too.
#[test]
fn passes_this_repository() {
    let root = crate::own_tree::whole();
    let files = crate::scan::repo_files(root).unwrap();
    assert_eq!(shape(root, &files), Vec::<String>::new());
}

#[test]
fn is_asked_the_hard_cases() {
    for bad in [FACTORY, PIN, RUNNING, "let root = crate::workspace_root();"] {
        at_the_edges(bad, Strings::Skipped, |text| !said(TESTS, text, &[]).is_empty());
    }
}
