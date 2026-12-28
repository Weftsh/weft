//! nextest's arguments for the Rust tests that are shaken, and what it lists for them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::Value;

use super::{Test, by_a_macro};
use crate::gates::{command, has_tool};
use crate::metadata::{cargo, field};
use crate::{Result, containers, images};

/// How many names one filter of nextest's holds: the system takes no argument over 128 KiB.
const NAMES: usize = 500;

/// nextest's arguments for these tests, wherever in their package they are: a module's path does not follow its file's.
pub(super) fn selection(tests: &[Test]) -> Vec<String> {
    let mut packages: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (package, name) in tests {
        let name = Some(name.as_str()).filter(|name| !by_a_macro(name));
        packages.entry(package).or_default().extend(name);
    }
    packages.retain(|_, names| !names.is_empty());
    let mut args = Vec::new();
    for (package, names) in packages {
        args.extend(["-p".to_owned(), package.to_owned()]);
        for names in names.chunks(NAMES) {
            let filter = format!("package(={package}) and test(/(^|::)({})$/)", names.join("|"));
            args.extend(["-E".to_owned(), filter]);
        }
    }
    args
}

/// nextest's arguments for the tests of that name in every package but those left out.
pub(super) fn everywhere(name: &str) -> Vec<String> {
    let filter = format!("test(/(^|::){name}$/)");
    let args = ["--workspace", "--exclude", containers::CRATE, "--exclude", images::CRATE, "-E", &filter];
    args.map(str::to_owned).to_vec()
}

/// A program of tests as nextest lists it, with those of its tests that are chosen.
#[derive(Debug)]
pub(super) struct Program {
    pub(super) package: String,
    /// nextest's name of it: `weft-router::bin/weft-router`.
    pub(super) id: String,
    /// `lib`, `bin`, `test` and so on, and its name among those.
    pub(super) kind: String,
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) cwd: PathBuf,
    pub(super) tests: BTreeSet<String>,
}

impl Program {
    pub(super) fn listed(&self) -> impl Iterator<Item = Test> {
        self.tests.iter().map(|name| (self.package.clone(), name.clone()))
    }
}

/// Builds the tests, and says which of them nextest has, by their programs.
pub(super) fn list(root: &Path, selected: &[String]) -> Result<Vec<Program>> {
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    if !has_tool(&cargo(), &["nextest", "--version"]) {
        return Err("cargo-nextest is not installed: `cargo install cargo-nextest --locked`".into());
    }
    println!("building {}", selected.join(" "));
    let mut args = vec!["nextest", "list", "--locked", "--message-format", "json"];
    args.extend(selected.iter().map(String::as_str));
    let output = command(root, &cargo(), &args, &[])?.stderr(Stdio::inherit()).output()?;
    if !output.status.success() {
        return Err(format!("the tests were not built: nextest ended with {}", output.status).into());
    }
    let json: Value = serde_json::from_slice(&output.stdout)?;
    let suites = field(&json, "rust-suites").as_object().ok_or("nextest listed no suites")?;
    let mut programs = Vec::new();
    for suite in suites.values() {
        let tests = field(suite, "testcases").as_object().into_iter().flatten();
        let ours = tests.filter(|(_, test)| field(field(test, "filter-match"), "status") == "matches");
        let tests: BTreeSet<String> = ours.map(|(name, _)| name.clone()).collect();
        if tests.is_empty() {
            continue;
        }
        let said = |key: &str| {
            let said = field(suite, key).as_str().map(str::to_owned);
            said.ok_or_else(|| format!("nextest listed a suite without its {key}"))
        };
        programs.push(Program {
            package: said("package-name")?,
            id: said("binary-id")?,
            kind: said("kind")?,
            name: said("binary-name")?,
            path: said("binary-path")?.into(),
            cwd: said("cwd")?.into(),
            tests,
        });
    }
    Ok(programs)
}
