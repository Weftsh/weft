//! Coverage (decision 0113): the share of each gated crate's lines its own tests run, held to the floor the PRD
//! sets for its layer. cargo-llvm-cov builds the crates with LLVM's instrumentation and counts by line, leaving
//! out tests and what only tests use (the testkit and the fakes). The domain is measured on its own and the rest
//! together: every crate's tests run the domain's code, and no other gated crate's tests run another's.
//!
//! A gated crate's tests run once, here, in place of the plain run (`gates` leaves them out of it), and this gate
//! runs last. In CI it builds in the run's own target directory: the dependencies the plain build made are used as
//! they are, only the workspace's crates build again, instrumented, and nothing builds after them. On a developer's
//! machine it builds in `target/llvm-cov-target`, so the plain build's artifacts stay plain. Either way it starts
//! and ends by removing every workspace crate's artifacts there.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::Result;
use crate::affected::Scope;
use crate::architecture::Architecture;
use crate::gates::{Mode, has_tool, run_with};
use crate::metadata::{self, Package, cargo, field};
use crate::only_tests_build::TestFiles;
use crate::rust_test_run::{self, How};
use crate::scan::repo_files;
use crate::temp_folder::TempFolder;

/// The least share of its lines a crate's own tests must run, by layer (PRD, "Quality gates").
const FLOORS: [(&str, f64); 4] =
    [("domain", 90.0), ("application", 90.0), ("adapter", 75.0), ("folders", 75.0)];

/// The crates that only tests use. A crate's own tests are left out by `TestFiles`, as no name says which they are.
const LEFT_OUT: &str = r"(testkit|fakes)(/|\.rs$)";

/// Which gated crates a run measures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Measure {
    Every,
    /// Those with a file of their own among a change's: a crate's coverage moves with its code and its tests.
    Touched(BTreeSet<String>),
}

/// A crate held to a floor.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Gated {
    pub(crate) name: String,
    dir: String,
    layer: String,
    floor: f64,
}

/// What one crate's own tests ran.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Share {
    name: String,
    floor: f64,
    lines: u64,
    covered: u64,
}

impl Share {
    fn percent(&self) -> f64 {
        if self.lines == 0 { 100.0 } else { 100.0 * self.covered as f64 / self.lines as f64 }
    }
}

/// Every crate whose layer has a floor.
pub(crate) fn gated(architecture: &Architecture, packages: &[Package]) -> Vec<Gated> {
    packages
        .iter()
        .filter_map(|package| {
            let layer = architecture.layer_of(&package.name)?;
            let (_, floor) = FLOORS.iter().find(|(name, _)| *name == layer)?;
            Some(Gated {
                name: package.name.clone(),
                dir: package.dir.clone(),
                layer: layer.to_owned(),
                floor: *floor,
            })
        })
        .collect()
}

/// The names of the gated crates `measure` picks, whether or not this machine can measure them.
pub(crate) fn names(root: &Path, measure: &Measure) -> Result<BTreeSet<String>> {
    Ok(picked(root, measure)?.into_iter().map(|crate_| crate_.name).collect())
}

fn picked(root: &Path, measure: &Measure) -> Result<Vec<Gated>> {
    let mut gated = gated(&Architecture::load(root)?, &metadata::workspace_packages(root)?);
    gated.retain(|crate_| match measure {
        Measure::Every => true,
        Measure::Touched(names) => names.contains(&crate_.name),
    });
    Ok(gated)
}

/// The gated crates `measure` picks, or none where cargo-llvm-cov cannot run on a developer's machine (CI fails).
pub(crate) fn chosen(root: &Path, mode: Mode, measure: &Measure) -> Result<Vec<Gated>> {
    let chosen = picked(root, measure)?;
    if chosen.is_empty() {
        return Ok(chosen);
    }
    match available() {
        Ok(()) => Ok(chosen),
        Err(why) if mode == Mode::Local => {
            eprintln!("  SKIPPED coverage: {why}. CI measures it.");
            Ok(Vec::new())
        }
        Err(why) => Err(format!("coverage, in CI: {why}").into()),
    }
}

/// Whether cargo-llvm-cov, cargo-nextest and LLVM's tools for this compiler are here.
fn available() -> std::result::Result<(), String> {
    if !has_tool(&cargo(), &["llvm-cov", "--version"]) {
        return Err("cargo-llvm-cov is not installed (cargo install cargo-llvm-cov)".to_owned());
    }
    if !has_tool(&cargo(), &["nextest", "--version"]) {
        return Err("cargo-nextest is not installed (cargo install cargo-nextest)".to_owned());
    }
    let libdir =
        Command::new("rustc").args(["--print", "target-libdir"]).output().map_err(|e| e.to_string())?;
    let tools = Path::new(String::from_utf8_lossy(&libdir.stdout).trim()).with_file_name("bin");
    if !tools.join("llvm-profdata").exists() {
        return Err(
            "LLVM's tools are not installed for this compiler (rustup component add llvm-tools)".to_owned()
        );
    }
    Ok(())
}

/// Measures `crates` and holds each to its floor.
pub(crate) fn gate(root: &Path, mode: Mode, crates: &[Gated]) -> Result {
    let target = (mode == Mode::Ci).then(|| target_dir(root));
    let env: Vec<(&str, &str)> =
        target.iter().map(|dir| ("CARGO_LLVM_COV_TARGET_DIR", dir.as_str())).collect();
    let (domain, rest): (Vec<&Gated>, Vec<&Gated>) = crates.iter().partition(|c| c.layer == "domain");
    // Every workspace crate's artifacts go first, whatever built them: the report reads every test binary it finds,
    // and one left from older code would count its lines as never run (cargo-llvm-cov cleans nothing under
    // `--no-report`), while a crate cargo built plain would be taken as it is, uncounted.
    llvm_cov(root, &["clean", "--workspace"], &env)?;
    let tests = TestFiles::of(root, &repo_files(root)?)?;
    let mut shares = Vec::new();
    for batch in [domain, rest].into_iter().filter(|batch| !batch.is_empty()) {
        let names: BTreeSet<String> = batch.iter().map(|c| c.name.clone()).collect();
        let prepared = rust_test_run::prepare(&Scope::Packages(names), mode)?;
        llvm_cov(root, &["clean", "--profraw-only"], &env)?;
        prepared.run(root, mode, How::Measured, &env)?;
        if prepared.under_sudo() {
            give_back(root, target.as_deref())?;
        }
        shares.extend(shares_of(&report(root, &env)?, root, &batch, &tests));
    }
    // Nothing instrumented stays behind: in CI it would go into the cache, and plain builds would take it as theirs.
    llvm_cov(root, &["clean", "--workspace"], &env)?;
    verdict(&shares)
}

/// `cargo xtask coverage [crate...]`: every gated crate, or those named, measured and held to their floors.
pub(crate) fn standalone(root: &Path, names: &[String]) -> Result {
    let measure =
        if names.is_empty() { Measure::Every } else { Measure::Touched(names.iter().cloned().collect()) };
    let crates = chosen(root, Mode::Ci, &measure)?;
    if let Some(unknown) = names.iter().find(|name| !crates.iter().any(|c| &&c.name == name)) {
        return Err(
            format!("{unknown} has no floor: only the domain, the application and the adapters do").into()
        );
    }
    gate(root, Mode::Local, &crates)
}

fn target_dir(root: &Path) -> String {
    std::env::var("CARGO_TARGET_DIR").unwrap_or_else(|_| root.join("target").to_string_lossy().into_owned())
}

/// Hands back what the container tests, run as root, counted: under umask 077 a test writes it for root alone.
fn give_back(root: &Path, target: Option<&str>) -> Result {
    let dir = target.map_or_else(|| root.join("target/llvm-cov-target"), Into::into);
    let id = |flag| {
        Command::new("id").arg(flag).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    let owner = format!("{}:{}", id("-u")?, id("-g")?);
    let dir = dir.to_string_lossy();
    let args =
        ["-n", "find", &dir, "-maxdepth", "1", "-name", "*.profraw", "-exec", "chown", &owner, "{}", "+"];
    run_with(root, "sudo", &args, &[])
}

fn llvm_cov(root: &Path, args: &[&str], env: &[(&str, &str)]) -> Result {
    let args: Vec<&str> = ["llvm-cov"].into_iter().chain(args.iter().copied()).collect();
    run_with(root, &cargo(), &args, env)
}

/// What the last run counted, file by file.
fn report(root: &Path, env: &[(&str, &str)]) -> Result<Value> {
    let dir = TempFolder::made("coverage")?;
    let out = dir.join("report.json");
    let out_arg = out.to_string_lossy().into_owned();
    let summary =
        ["report", "--json", "--summary-only", "--ignore-filename-regex", LEFT_OUT, "--output-path"];
    let args: Vec<&str> = summary.into_iter().chain([out_arg.as_str()]).collect();
    llvm_cov(root, &args, env)?;
    Ok(serde_json::from_str(&std::fs::read_to_string(&out)?)?)
}

/// The lines of each of `crates` in `report`, without its `tests`, and how many of them ran.
fn shares_of(report: &Value, root: &Path, crates: &[&Gated], tests: &TestFiles) -> Vec<Share> {
    let data = field(report, "data").as_array().and_then(|data| data.first()).unwrap_or(&Value::Null);
    let files = field(data, "files").as_array().map(Vec::as_slice).unwrap_or_default();
    crates
        .iter()
        .map(|crate_| {
            let dir = root.join(&crate_.dir);
            let (lines, covered) = files
                .iter()
                .filter(|file| {
                    field(file, "filename").as_str().map(Path::new).is_some_and(|name| {
                        let of_tests = |file: &Path| file.to_str().is_some_and(|file| tests.has(file));
                        name.starts_with(&dir) && !name.strip_prefix(root).is_ok_and(of_tests)
                    })
                })
                .map(|file| field(field(file, "summary"), "lines"))
                .fold((0, 0), |(lines, covered), counted| {
                    // ast-grep-ignore: json-as-unwrap-or — llvm-cov summary counts default to 0 when a key is absent
                    let count = |key| field(counted, key).as_u64().unwrap_or(0);
                    (lines + count("count"), covered + count("covered"))
                });
            Share { name: crate_.name.clone(), floor: crate_.floor, lines, covered }
        })
        .collect()
}

/// Every share printed, and an error naming each under its floor.
pub(crate) fn verdict(shares: &[Share]) -> Result {
    let mut under = Vec::new();
    for share in shares {
        let low = share.percent() < share.floor;
        let mark = if low { "UNDER" } else { "ok" };
        println!(
            "  {mark:5} {:<32} {:>6.2}% of {:>5} lines (floor {}%)",
            share.name,
            share.percent(),
            share.lines,
            share.floor
        );
        if low {
            under.push(format!(
                "{}'s own tests run {:.2}% of its lines, under the {}% its layer asks: test what they do not run",
                share.name,
                share.percent(),
                share.floor
            ));
        }
    }
    if under.is_empty() { Ok(()) } else { Err(under.join("\n").into()) }
}

#[cfg(test)]
#[path = "coverage_tests.rs"]
mod tests;
