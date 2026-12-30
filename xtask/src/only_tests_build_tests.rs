use super::{TestFiles, modules, of_tests_by_place};
use crate::scan::{Strings, at_the_edges, repo_files};

/// Those of `sources` that only tests build, by their names in order.
fn alone(sources: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<_> = sources.iter().map(|(file, text)| (*file, modules(text))).collect();
    let mut alone: Vec<String> = TestFiles::among(&sources).alone.into_iter().collect();
    alone.sort();
    alone
}

const LIB: &str = "crates/adapters/s3/src/lib.rs";
const STAND_IN: &str = "crates/adapters/s3/src/stand_in.rs";

#[test]
fn knows_a_file_by_the_attribute_of_its_mod_wherever_that_stands() {
    for named in [
        "#[cfg(test)]\nmod stand_in;\n",
        "#[cfg(test)]\npub(crate) mod stand_in;\n",
        "#[cfg(test)]\npub(in crate::http) mod stand_in;\n",
        "#[cfg(all(test, target_os = \"linux\"))]\nmod stand_in;\n",
        "#[cfg(test)]\n#[path = \"stand_in.rs\"]\nmod other;\n",
        "#[path = \"stand_in.rs\"]\n#[cfg(test)]\nmod other;\n",
        "#[cfg(test)]\n#[allow(dead_code)]\n// Why.\n#[path = \"stand_in.rs\"]\nmod other;\n",
        "#[cfg(test)]\n#[expect(\n    dead_code,\n    reason = \"not all of it is used yet\"\n)]\nmod stand_in;\n",
        "fn ships() {}\n\n/// What answers.\n#[cfg(test)]\nmod stand_in;\n\nmod other;\n",
    ] {
        assert_eq!(alone(&[(LIB, named), (STAND_IN, "")]), [STAND_IN], "{named}");
    }
}

#[test]
fn a_file_that_ships_is_none_whatever_its_name_says() {
    let file = "crates/adapters/s3/src/web_tests.rs";
    for named in [
        "mod web_tests;\n",
        "#[cfg(any(test, unix))]\nmod web_tests;\n",
        "#[cfg(not(test))]\nmod web_tests;\n",
        "#[cfg(test)]\nmod other;\nmod web_tests;\n",
        "#[cfg(test)]\nfn early() {}\nmod web_tests;\n",
        "// #[cfg(test)]\nmod web_tests;\n",
        // Nothing builds it, which `unnamed_files.rs` refuses.
        "",
    ] {
        assert_eq!(alone(&[(LIB, named), (file, "")]), Vec::<String>::new(), "{named}");
    }
}

#[test]
fn a_file_named_for_tests_and_for_what_ships_ships() {
    let twice = "#[cfg(test)]\n#[path = \"stand_in.rs\"]\nmod again;\nmod stand_in;\n";
    assert_eq!(alone(&[(LIB, twice), (STAND_IN, "")]), Vec::<String>::new());
    let elsewhere = "#[path = \"../../s3/src/stand_in.rs\"]\nmod shared;\n";
    let files = [
        ("crates/adapters/fs/src/lib.rs", elsewhere),
        (LIB, "#[cfg(test)]\nmod stand_in;\n"),
        (STAND_IN, "mod below;\n"),
        ("crates/adapters/s3/src/stand_in/below.rs", ""),
    ];
    assert_eq!(alone(&files), Vec::<String>::new());
    // Cargo builds a program's root, whoever else names it.
    let root = [
        ("bins/a/src/main.rs", "#[cfg(test)]\nmod tests;\n"),
        ("bins/a/src/tests.rs", "#[path = \"main.rs\"]\nmod it;\n"),
    ];
    assert_eq!(alone(&root), ["bins/a/src/tests.rs"]);
}

#[test]
fn what_only_test_files_name_is_one_however_deep() {
    let files = [
        (LIB, "#[cfg(test)]\nmod tests;\nmod ships;\n"),
        ("crates/adapters/s3/src/ships.rs", "#[cfg(test)]\n#[path = \"ships_checks.rs\"]\nmod checks;\n"),
        ("crates/adapters/s3/src/ships_checks.rs", ""),
        ("crates/adapters/s3/src/tests.rs", "mod one;\n"),
        ("crates/adapters/s3/src/tests/one.rs", "mod two;\n"),
        ("crates/adapters/s3/src/tests/one/two.rs", ""),
    ];
    assert_eq!(
        alone(&files),
        [
            "crates/adapters/s3/src/ships_checks.rs",
            "crates/adapters/s3/src/tests.rs",
            "crates/adapters/s3/src/tests/one.rs",
            "crates/adapters/s3/src/tests/one/two.rs"
        ]
    );
}

#[test]
fn knows_by_its_place_what_no_mod_names() {
    let files = [
        ("bins/cli/tests/common/mod.rs", ""),
        ("bins/cli/tests/real.rs", "mod common;\n"),
        ("crates/features/src/lib.rs", "mod steps;\n"),
        ("crates/features/src/steps.rs", ""),
        ("crates/testkit/src/lib.rs", ""),
        // Not a crate's own `tests/`: a module of what ships.
        ("crates/x/src/lib.rs", "mod tests;\n"),
        ("crates/x/src/tests/mod.rs", ""),
    ];
    let known: Vec<_> = files.iter().map(|(file, _)| *file).take(5).collect();
    assert_eq!(alone(&files), known);
}

/// Whether a check took `file` for a test's by its name, in one of the ways there were before this.
fn known_by_name(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap();
    name.ends_with("_tests.rs")
        || name.starts_with("tests_")
        || ["tests.rs", "stand_in.rs", "leftovers.rs"].contains(&name)
        || file.contains("/tests/")
        || of_tests_by_place(file)
        || ["xtask/src/deploy_scripts_sandbox.rs", "xtask/src/changelog_repo.rs"].contains(&file)
}

/// `cargo xtask check` goes by the same look at every change, so no change to another crate has to start this one.
#[test]
fn in_this_repository_no_file_known_by_its_name_is_lost() {
    let root = crate::own_tree::whole();
    let files = repo_files(root).unwrap();
    let tests = TestFiles::of(root, &files).unwrap();
    let ours = |file: &&String| {
        file.ends_with(".rs") && ["bins/", "crates/", "xtask/"].iter().any(|at| file.starts_with(at))
    };
    let known: Vec<&String> = files.iter().filter(ours).filter(|file| known_by_name(file)).collect();
    assert!(known.len() > 500, "{}", known.len());
    let lost: Vec<_> = known.into_iter().filter(|file| !tests.has(file)).collect();
    // The two that run the Rust tests and the web's, and ship.
    assert_eq!(lost, ["xtask/src/rust_tests.rs", "xtask/src/web_tests.rs"]);
    for file in ["bins/control-plane/src/fixtures.rs", STAND_IN, "xtask/src/own_tree.rs"] {
        assert!(tests.has(file), "{file}");
    }
}

#[test]
fn is_asked_the_hard_cases() {
    at_the_edges("#[cfg(test)]\nmod stand_in;", Strings::Skipped, |text| {
        !alone(&[(LIB, text), (STAND_IN, "")]).is_empty()
    });
}
