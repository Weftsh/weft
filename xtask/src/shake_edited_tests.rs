use super::*;
use crate::changelog::repo::Repo;
use crate::images;
use crate::own_tree::file;
use crate::scan::{Strings, at_the_edges};
use crate::shake::{asked, shaken};

#[test]
fn finds_the_functions_under_a_test_attribute_and_none_in_a_comment_or_a_string() {
    let text = r##"
        #[test]
        fn plain() { helper(); }
        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        #[cfg(target_os = "linux")]
        /// #[test] fn in_a_doc_comment() {}
        pub(crate) async fn with_more_attributes() {}
        #[cfg(test)]
        fn helper() { let quote = '"'; }
        // #[test] fn in_a_comment() {}
        /* #[test] /* nested */ fn in_a_long_comment() {} */
        const TEXT: &str = "#[test] fn in_a_string() {}";
        const RAW: &str = r#"#[test] fn in_a_raw_string() { "" }"#;
        proptest! { #[test] fn under_proptest(x in 0..9) {} }
        macro_rules! cases { ($($case:ident),+) => { $( #[test] fn $case() {} )+ } }
        fn after() {}
    "##;
    let names: Vec<String> = tests_in(text).into_iter().map(|test| test.name).collect();
    assert_eq!(names, ["plain", "with_more_attributes", "under_proptest", "$case"]);
}

#[test]
fn is_not_misled_by_a_quote_a_comment_or_a_string() {
    for attribute in ["#[test]", "#[tokio::test(start_paused = true)]"] {
        let test = format!("{attribute} fn seen() {{}}");
        at_the_edges(&test, Strings::Skipped, |text| tests_in(text).iter().any(|test| test.name == "seen"));
    }
}

/// Each hard thing at once: a brace and a `#[test]` where they are no code, and a module inside the file.
const FILE: &str = r##"const LIMIT: u8 = 1;

fn helper() {}

/// What it is for.
#[test]
// Between its attributes.
#[cfg(unix)]
fn first() {
    let text = "} #[test] fn in_a_string() {";
    // } #[test] fn in_a_comment() {
    if text.contains('}') {
        helper();
    }
    let raw = r#"}"#;
}

mod inside {
    #[tokio::test(flavor = "multi_thread")]
    async fn second() {
        super::helper();
        let last = "second";
    }
}

#[test]
fn third() {
    let last = "third";
}
"##;

/// The tests that `FILE` with `old` replaced by `new` adds or edits.
fn after(old: &str, new: &str) -> Vec<String> {
    assert_eq!(FILE.matches(old).count(), 1, "{old:?} stands in it once");
    touched(FILE, &FILE.replace(old, new)).into_iter().map(|test| test.name).collect()
}

#[test]
fn a_test_is_edited_when_a_line_from_its_first_attribute_to_its_closing_brace_is() {
    for (old, new, edited) in [
        ("#[cfg(unix)]", "#[cfg(windows)]", "first"),
        ("// Between its attributes.\n", "", "first"),
        ("fn first()", "fn renamed()", "renamed"),
        ("in_a_string() {", "in_a_string() {{", "first"),
        ("// } #[test] fn in_a_comment() {\n", "\n", "first"),
        ("    let raw = r#\"}\"#;\n", "", "first"),
        ("flavor = \"multi_thread\"", "", "second"),
        ("        let last = \"second\";\n", "", "second"),
        ("    let last = \"third\";\n", "", "third"),
        ("    let last = \"third\";\n", "    let last = \"third\";\n    helper();\n", "third"),
    ] {
        assert_eq!(after(old, new), [edited], "{old:?} to {new:?}");
    }
}

#[test]
fn a_test_is_not_edited_by_what_changes_around_it() {
    for (old, new) in [
        ("LIMIT: u8 = 1", "LIMIT: u8 = 2"),
        ("fn helper() {}", "fn helper() {\n    let more = 1;\n}"),
        ("/// What it is for.", "/// What else it is for."),
        ("mod inside {\n", "mod inside {\n    use super::*;\n\n"),
        ("\n#[test]\nfn third() {\n    let last = \"third\";\n}\n", ""),
    ] {
        assert!(after(old, new).is_empty(), "{old:?} to {new:?}: {:?}", after(old, new));
    }
}

/// git gives these lines as the closing brace of the one before it up to its own last line.
#[test]
fn a_test_put_between_two_others_is_added_and_they_are_as_they_were() {
    let more = "\n#[test]\nfn added() {\n    let last = 1;\n}\n";
    assert_eq!(after("\nmod inside {", &format!("{more}\nmod inside {{")), ["added"]);
    // One like another, in a module of its own.
    let twin = "mod other {\n    #[test]\n    fn a() {}\n}\n";
    let names = touched(twin, &format!("{twin}{}", twin.replace("other", "twin")));
    assert_eq!(names.into_iter().map(|test| test.name).collect::<Vec<_>>(), ["a"]);
}

/// A repository of a crate whose tests are left out, with `FILE` in it, on a branch of its own.
fn repo(name: &str) -> Repo {
    let repo = Repo::new(&format!("shake-edited-{name}"));
    repo.write("Cargo.toml", "[workspace]\nmembers = [\"runc\", \"images\"]\nresolver = \"2\"\n");
    for (folder, package) in [("runc", containers::CRATE), ("images", images::CRATE)] {
        let manifest = format!("[package]\nname = \"{package}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n");
        repo.write(&format!("{folder}/Cargo.toml"), &manifest);
    }
    let of_images = "#[test]\nfn builds() {}\n\n#[test]\nfn first() {}\n";
    repo.write("images/src/lib.rs", of_images);
    repo.write("runc/src/lib.rs", FILE);
    repo.write("runc/src/mains.rs", "#[test]\nfn of_main() {}\n");
    let scripted = "crates/features/src/scripted.rs";
    repo.write(scripted, &std::fs::read_to_string(file(scripted)).unwrap());
    repo.commit("A crate");
    repo.git(&["checkout", "-q", "-b", "change"]);
    repo
}

fn runc(names: &[&str]) -> BTreeSet<Test> {
    names.iter().map(|name| (containers::CRATE.to_owned(), (*name).to_owned())).collect()
}

#[test]
fn takes_what_is_committed_and_what_is_not_and_every_test_of_a_new_file() {
    let repo = repo("since");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("runc/src/mains.rs", "#[test]\nfn of_main() { }\n");
    repo.commit("Main goes on");
    repo.git(&["checkout", "-q", "change"]);
    repo.write("runc/src/added.rs", "#[test]\nfn committed() {}\n");
    repo.write("runc/src/lib.rs", &FILE.replace("\"second\"", "\"2\""));
    repo.commit("The change");
    repo.write("runc/src/lib.rs", &FILE.replace("\"second\"", "\"2\"").replace("\"third\"", "\"3\""));
    repo.write("runc/src/unknown to git.rs", "#[test]\nfn one() {}\n\n#[test]\nfn two() {}\n");
    let files = ["lib.rs", "mains.rs", "added.rs", "unknown to git.rs", "gone.rs"];
    let files = files.map(|file| format!("runc/src/{file}"));
    let all = runc(&["committed", "one", "second", "third", "two"]);
    assert_eq!(edited(&repo.dir, "main", &files).unwrap(), all);
    assert_eq!(edited(&repo.dir, "main", &files[1..3]).unwrap(), runc(&["committed"]));
    let refused = edited(&repo.dir, "gone", &files).unwrap_err().to_string();
    assert!(refused.contains("gone is no commit this clone has"), "{refused}");
}

const RUN_ONE: &str = "to run one, as root or with sudo: cargo xtask shake --test <name>";

#[test]
fn a_change_of_tests_that_do_not_run_ends_by_naming_its_own_and_counting_the_others() {
    let repo = repo("said");
    repo.write("runc/src/lib.rs", &FILE.replace("\"second\"", "\"2\""));
    let since_main = asked(&repo.dir, &["--base", "main"]).unwrap();
    assert!(since_main.tests.is_empty());
    let expected = format!(
        "left out: 3 tests of weft-adapter-runc: the tests of this crate need root\n\
         the change itself adds or edits 1 of them, and 2 only stand in a file it changes:\n  \
         weft-adapter-runc second\n\
         to run these, as root or with sudo: cargo xtask shake --containers --base main\n{RUN_ONE}"
    );
    assert_eq!(since_main.left, expected);

    // Nothing else of it runs, and nothing is built.
    let ended = shaken(&repo.dir, Path::new("none"), asked(&repo.dir, &["--base", "main"]).unwrap());
    assert_eq!(with_left(ended, &expected).unwrap(), format!("\n{expected}\n"));

    repo.write("runc/src/lib.rs", &FILE.replace("u8 = 1", "u8 = 2"));
    let helper = asked(&repo.dir, &["--base", "main"]).unwrap().left;
    let none = "the change itself adds or edits none of them, and 3 only stand in a file it changes\n";
    assert!(helper.contains(none) && !helper.contains("--containers"), "{helper}");
}

#[test]
fn the_containers_run_takes_the_changes_own_tests_of_that_crate_and_none_that_a_macro_names() {
    let repo = repo("own");
    repo.write("images/src/lib.rs", "#[test]\nfn builds() { }\n");
    let macros = "macro_rules! m { ($case:ident) => { #[test] fn $case() {} } }";
    repo.write("runc/src/lib.rs", &format!("{}{macros}\n", FILE.replace("\"second\"", "\"2\"")));
    let files = ["images/src/lib.rs", "runc/src/lib.rs"].map(str::to_owned);
    assert_eq!(in_containers::own(&repo.dir, "main", &files).unwrap(), runc(&["second"]));

    // With none it needs no root and builds nothing: there is no such program.
    repo.write("runc/src/lib.rs", &FILE.replace("u8 = 1", "u8 = 2"));
    assert!(in_containers::own(&repo.dir, "main", &files).unwrap().is_empty());
    in_containers::run(&repo.dir, Path::new("none"), &["--base", "main"]).unwrap();
    let refused = in_containers::run(&repo.dir, Path::new("none"), &["--test", "second"]).unwrap_err();
    assert_eq!(refused.to_string(), crate::shake::USAGE);
}

#[test]
fn a_test_asked_for_by_name_that_is_left_out_is_refused_with_what_runs_it() {
    let repo = repo("named");
    let refused = asked(&repo.dir, &["--test", "tests::builds"]).err().unwrap().to_string();
    assert!(
        refused.starts_with("tests::builds is left out, so nothing ran\nleft out: 1 test of"),
        "{refused}"
    );
    let run_one = "to run one: cargo nextest run -p weft-adapter-buildah <name>";
    assert!(refused.ends_with(&format!("\n  weft-adapter-buildah builds\n{run_one}")), "{refused}");
}

#[test]
fn a_test_that_makes_a_container_runs_when_asked_for_by_name_and_a_macros_is_said_not_to() {
    let repo = repo("containers");
    let container = asked(&repo.dir, &["--test", "inside::second"]).unwrap();
    assert_eq!(
        (container.containers, container.tests),
        (runc(&["second"]).into_iter().collect(), Vec::new())
    );
    assert_eq!(container.left, "");

    let both = asked(&repo.dir, &["--test", "first"]).unwrap();
    assert_eq!(both.containers, Vec::from_iter(runc(&["first"])));
    assert!(both.left.contains("left out: 1 test of weft-adapter-buildah"), "{}", both.left);

    repo.write("runc/src/macros.rs", "cases!(of_a_macro);\n");
    let macros = asked(&repo.dir, &["--test", "of_a_macro"]).unwrap();
    assert!(macros.containers.is_empty() && macros.tests.is_empty());
    assert!(macros.left.contains("weft-adapter-runc"), "{}", macros.left);
}

#[test]
fn says_it_last_whether_the_others_held_or_not() {
    assert_eq!(with_left(Ok(()), "left out: 1").unwrap(), "\nleft out: 1\n");
    let red = with_left(Err("see above".into()), "left out: 1").unwrap_err();
    assert_eq!(red.to_string(), "see above\n\nleft out: 1");
    assert_eq!(with_left(Ok(()), "").unwrap(), "");
    assert_eq!(with_left(Err("see above".into()), "").unwrap_err().to_string(), "see above");
}

#[test]
fn says_how_to_run_a_test_of_each_crate_and_a_scenario() {
    let test = |package: &str, name: &str| (package.to_owned(), name.to_owned());
    let all = [test(images::CRATE, "a"), test(containers::CRATE, "b"), test("weft-features", SCENARIOS)];
    let said = left(&all, Some(("main", &BTreeSet::from([all[0].clone(), all[1].clone()]))));
    for part in [
        "left out: 1 test of weft-adapter-buildah: the tests of this crate build images\n\
         the change itself adds or edits 1 of them:\n  weft-adapter-buildah a\n\
         to run one: cargo nextest run -p weft-adapter-buildah <name>",
        RUN_ONE,
        "`cargo xtask shake --scenario <file>:<line>` runs one",
    ] {
        assert!(said.contains(part), "{part} is not in: {said}");
    }
    assert!(!said.contains("-p weft-features"), "{said}");
}
