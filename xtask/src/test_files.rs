//! Static gate: every test file is one that something CI runs takes. Nothing else says so when none does: ten files of
//! `tools/walk` passed by hand and in no workflow (#471), and `tools/lib/prebuilt-bins_test.sh` was run by nothing (#77).
//! Rust's tests are cargo's to find (`unnamed_files.rs`), and the scenarios `bddgen`'s.

use std::path::Path;
use std::process::Command;

use crate::tlc::DROP_RULES_TEST;
use crate::tools_lib;
use crate::web_suites::{Pattern, Suite};

const ENDS: [&str; 7] =
    [".test.mjs", ".test.cjs", ".test.js", ".test.ts", ".test.tsx", "_test.sh", "_test.py"];

/// The reporter that says what a file printed that ended outside its tests.
const REPORTER: &str = "xtask/src/node_files_that_ended.mjs";

/// The files that a script under `web/` takes, by the script.
type Taken = Vec<(Suite, Vec<Pattern>)>;

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let web = match by_the_web(root) {
        Ok(web) => web,
        Err(problem) => return vec![problem],
    };
    let by_tlc = |file: &str| file == DROP_RULES_TEST;
    let unrun =
        unrun(files, &[&tools_lib::takes, &is_of_the_tools, &by_tlc, &|file| is_of_the_web(file, &web)]);
    unrun.into_iter().map(|file| refusal(file, &web)).collect()
}

/// The test files that none of `runners` takes.
fn unrun<'a>(files: &'a [String], runners: &[&dyn Fn(&str) -> bool]) -> Vec<&'a str> {
    let tests = files.iter().map(String::as_str).filter(|file| is_a_test(file));
    tests.filter(|file| !runners.iter().any(|takes| takes(file))).collect()
}

fn by_the_web(root: &Path) -> Result<Taken, String> {
    Suite::ALL.into_iter().map(|suite| Ok((suite, suite.patterns(root)?))).collect()
}

pub(crate) fn is_a_test(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    ENDS.iter().any(|end| name.ends_with(end)) || (name.starts_with("test_") && name.ends_with(".py"))
}

/// Whether `file` is one of node's tests of the scripts under `tools/`. A change to one starts xtask's tests, which run it.
pub(crate) fn is_of_the_tools(file: &str) -> bool {
    file.starts_with("tools/") && file.ends_with(".test.mjs")
}

fn is_of_the_web(file: &str, web: &Taken) -> bool {
    web.iter().any(|(_, patterns)| patterns.iter().any(|pattern| pattern.takes(file)))
}

fn refusal(file: &str, web: &Taken) -> String {
    let near = |(suite, patterns): &(Suite, Vec<Pattern>)| {
        let (folder, script) = suite.at();
        let looks: Vec<&str> = patterns.iter().map(|pattern| pattern.text.as_str()).collect();
        (folder != "web" && file.starts_with(&format!("{folder}/"))).then(|| {
            format!(
                "put it where the script `{script}` of {folder}/package.json looks ({}), or widen a pattern there; to \
                 `sh`, `**` is one folder deep",
                looks.join(", ")
            )
        })
    };
    let to_do = web.iter().find_map(near).unwrap_or_else(|| {
        "a `_test.sh` or `_test.py` belongs in tools/lib/ or tools/factory/, one of node's anywhere under tools/ with a \
         name that ends in `.test.mjs`, and one of a web package where a script in `Suite` (xtask/src/web_suites.rs) looks"
            .to_owned()
    });
    format!("{file}: nothing in CI runs this test, so it holds nothing: {to_do}")
}

/// Node's tests under `tools/` that xtask's own test runs: all but those a script under `web/` takes.
pub(crate) fn of_the_tools(root: &Path, files: &[String]) -> Result<Vec<String>, String> {
    let web = by_the_web(root)?;
    Ok(files.iter().filter(|file| is_of_the_tools(file) && !is_of_the_web(file, &web)).cloned().collect())
}

/// What starts `tests` in one `node --test` in `root`, and what starts them the same way by hand, ahead of their names. Its
/// report is on stdout, and on stderr what a file printed that ended outside its tests. xtask's own test starts them with
/// it, and `shake_scripts.rs` one of them. Both read that report, which has no colours, as the caller's wish for them
/// stays out with the rest of its environment.
pub(crate) fn command(root: &Path, node: &str, tests: &[String]) -> (Command, String) {
    let mut command = Command::new(node);
    let by_hand = tools_lib::only_what_is_named(&mut command);
    command.current_dir(root);
    command.args(["--test", "--test-reporter=spec", "--test-reporter-destination=stdout"]);
    command.arg(format!("--test-reporter={}", root.join(REPORTER).display()));
    command.arg("--test-reporter-destination=stderr").args(tests);
    (command, format!("{by_hand} {node} --test"))
}

/// Puts the reporter that [`command`] looks for in `root`, a test's own folder.
#[cfg(test)]
pub(crate) fn give_reporter(root: &Path) {
    let there = root.join(REPORTER);
    std::fs::create_dir_all(there.parent().unwrap()).unwrap();
    std::fs::copy(crate::own_tree::file(REPORTER), there).unwrap();
}

#[cfg(test)]
#[path = "test_files_tests.rs"]
mod tests;
