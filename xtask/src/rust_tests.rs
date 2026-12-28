//! The Rust tests: what this machine can run (a throwaway Postgres, root for the container tests, buildah), and
//! nextest over it, plain or measured for coverage (`coverage.rs`, decision 0113).

use std::collections::BTreeSet;
use std::path::Path;

use crate::affected::Scope;
use crate::containers::{self, AsRoot};
use crate::gates::{Mode, missing, run_with, skip};
use crate::legs::Part;
use crate::metadata::cargo;
use crate::postgres::{self, Throwaway};
use crate::{Result, images, parted};

/// The crates of a scope this machine can test, and how.
pub(crate) struct Prepared {
    /// Kept for as long as the tests run, and stopped when dropped.
    database: Option<Throwaway>,
    /// `cargo` arguments selecting the crates that run as whoever runs the gates, if any.
    plain: Option<Vec<String>>,
    /// The command the container tests run under, when they run as root through it.
    sudo: Option<&'static str>,
    /// Tests to leave out, by the module they are in.
    leave_out: Vec<&'static str>,
    /// Whether the scenarios of `specs/features` are among the crates that run plain.
    scenarios: bool,
}

/// How nextest runs the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    Plain,
    /// The tests of one part of a leg split across runners.
    Part(Part),
    /// Under cargo-llvm-cov, keeping what it counts for a report. It cleans nothing first (`--no-report` is
    /// `--no-clean` too): the coverage gate cleans before it measures.
    Measured,
}

/// The tests of `scope` as this machine can run them. A laptop leaves out, loudly, what it cannot (no Postgres,
/// no root for the containers, no buildah, no CRIU); CI fails.
pub(crate) fn prepare(scope: &Scope, mode: Mode) -> Result<Prepared> {
    let (database, scope, trips) = database_for(scope, mode)?;
    let scope = images::scope_for(scope, mode)?;
    let (scope, sudo) = containers_for(&scope, mode)?;
    let containers = scope.has(containers::CRATE) || sudo.is_some();
    let leave_out = [
        trips,
        left_out(containers, mode, containers::snapshots, containers::SNAPSHOT_TESTS, "snapshot tests")?,
        left_out(containers, mode, containers::delegation, containers::DELEGATION_TESTS, DELEGATION)?,
        left_out(containers, mode, containers::gvisor, containers::GVISOR_TESTS, "tests under gVisor")?,
    ]
    .into_iter()
    .flatten()
    .collect();
    let scenarios = scope.has(parted::SCENARIOS_CRATE);
    Ok(Prepared { database, plain: selection(&scope), sudo, leave_out, scenarios })
}

impl Prepared {
    /// Whether the container tests run as root through `sudo`: what they leave behind is root's.
    pub(crate) const fn under_sudo(&self) -> bool {
        self.sudo.is_some()
    }

    /// Runs them. `env` is set for every test as well as the database's address.
    pub(crate) fn run(&self, root: &Path, mode: Mode, how: How, env: &[(&str, &str)]) -> Result {
        if self.plain.is_none() && self.sudo.is_none() {
            return skip("no crate changed");
        }
        let mut env = env.to_vec();
        if let Some(database) = &self.database {
            env.push((postgres::URL_VAR, database.url.as_str()));
        }
        if let Some(selected) = &self.plain {
            match how {
                How::Part(part) if part != Part::WHOLE && self.scenarios => {
                    parted::run(root, selected, &env, part, &self.leave_out)?;
                }
                _ => nextest(root, selected, &env, mode, how, &self.leave_out)?,
            }
        }
        if let Some(sudo) = self.sudo {
            // The container tests alone run under sudo, each binary as root.
            let variable = containers::runner_variable()?;
            let runc = ["-p".to_owned(), containers::CRATE.to_owned()];
            let env: Vec<(&str, &str)> = env.iter().copied().chain([(variable.as_str(), sudo)]).collect();
            nextest(root, &runc, &env, mode, how, &self.leave_out)?;
        }
        Ok(())
    }
}

/// The plain tests of `scope`.
pub(crate) fn tests(root: &Path, scope: &Scope, mode: Mode) -> Result {
    prepare(scope, mode)?.run(root, mode, How::Plain, &[])
}

/// The plain tests of `scope` that fall in `part`: nextest puts each test in one part by a hash of its name, and the
/// scenarios, which are one test, divide themselves (`parted.rs`). So the parts together run everything, and each once.
pub(crate) fn part(root: &Path, scope: &Scope, mode: Mode, part: Part) -> Result {
    prepare(scope, mode)?.run(root, mode, How::Part(part), &[])
}

/// The tests that make containers, and no other: root's, on a runner of their own in CI.
pub(crate) fn containers_alone(root: &Path, mode: Mode) -> Result {
    tests(root, &Scope::Packages(BTreeSet::from([containers::CRATE.to_owned()])), mode)
}

const DELEGATION: &str = "tests of cgroups systemd hands the agent";

/// `cargo` arguments selecting the crates in `scope`, or `None` when there are none.
pub(crate) fn selection(scope: &Scope) -> Option<Vec<String>> {
    match scope {
        Scope::Everything => Some(vec!["--workspace".to_owned()]),
        Scope::AllBut(names) => Some(
            ["--workspace"]
                .into_iter()
                .map(str::to_owned)
                .chain(names.iter().flat_map(|n| ["--exclude".to_owned(), n.clone()]))
                .collect(),
        ),
        Scope::Packages(names) if names.is_empty() => None,
        Scope::Packages(names) => Some(names.iter().flat_map(|n| ["-p".to_owned(), n.clone()]).collect()),
    }
}

/// Whether to leave out some of the container tests (`tests`, by the module they are in), when the container tests
/// run: those that snapshot with CRIU, those of a cgroup systemd hands an agent that is not root (systemd 254 or later
/// on cgroup v2), those under gVisor. A machine that cannot run them (`can`) leaves them out, loudly; CI fails.
fn left_out(
    containers: bool,
    mode: Mode,
    can: fn() -> std::result::Result<(), String>,
    tests: &'static str,
    what: &str,
) -> Result<Option<&'static str>> {
    if !containers {
        return Ok(None);
    }
    match can() {
        Ok(()) => Ok(None),
        Err(why) if mode == Mode::Local => {
            eprintln!("  SKIPPED {}'s {what}: {why}. CI runs them.", containers::CRATE);
            Ok(Some(tests))
        }
        Err(why) => Err(format!("{}'s {what}, in CI: {why}", containers::CRATE).into()),
    }
}

/// nextest's filter that leaves out every test in one of the modules `skip` names, wherever it is in the test's path, as
/// `cargo test --skip` reads them: `delegation::on_systemd::with_runsc::` needs systemd and runsc both.
pub(crate) fn leaving_out(skip: &[&str]) -> Option<String> {
    (!skip.is_empty())
        .then(|| skip.iter().map(|module| format!("not test(/{module}/)")).collect::<Vec<_>>().join(" and "))
}

/// Runs the tests of `selected`, leaving out those in one of the modules `skip` names.
fn nextest(
    root: &Path,
    selected: &[String],
    env: &[(&str, &str)],
    mode: Mode,
    how: How,
    skip: &[&str],
) -> Result {
    let selected: Vec<&str> = selected.iter().map(String::as_str).collect();
    let filter = leaving_out(skip);
    // Every failing test in one run: the tests take seconds where building them takes minutes, so stopping at the first
    // would have the next one found by another push.
    let run = ["--locked", "--no-tests=pass", "--status-level", "fail", "--no-fail-fast"];
    let mut args: Vec<&str> = match how {
        How::Measured => vec!["llvm-cov", "nextest", "--no-report"],
        _ if crate::gates::has_tool(&cargo(), &["nextest", "--version"]) => vec!["nextest", "run"],
        How::Plain => return plain_cargo_test(root, &selected, env, mode, skip),
        // `cargo test` has no parts: running every test in each would hide that the split is not one.
        How::Part(_) => return Err(parted::NEEDS_NEXTEST.into()),
    };
    let partition = match how {
        How::Part(part) if part != Part::WHOLE => Some(format!("hash:{part}")),
        _ => None,
    };
    if let Some(partition) = &partition {
        args.extend(["--partition", partition.as_str()]);
    }
    args.extend(run);
    args.extend(&selected);
    if let Some(filter) = &filter {
        args.extend(["-E", filter.as_str()]);
    }
    run_with(root, &cargo(), &args, env)
}

/// `cargo test`, where cargo-nextest is missing from a laptop.
fn plain_cargo_test(
    root: &Path,
    selected: &[&str],
    env: &[(&str, &str)],
    mode: Mode,
    skip: &[&str],
) -> Result {
    if mode == Mode::Ci {
        return missing("cargo-nextest", mode);
    }
    eprintln!(
        "  cargo-nextest not installed: falling back to cargo test (install: cargo install cargo-nextest)"
    );
    let mut args = vec!["test", "--locked"];
    args.extend(selected);
    if !skip.is_empty() {
        args.push("--");
        for prefix in skip {
            args.extend(["--skip", prefix]);
        }
    }
    run_with(root, &cargo(), &args, env)
}

/// The scope to test as it is, and the command the container tests run under when they need one. Without root
/// or runc a laptop leaves them out, loudly; CI fails.
fn containers_for(scope: &Scope, mode: Mode) -> Result<(Scope, Option<&'static str>)> {
    if !scope.has(containers::CRATE) {
        return Ok((scope.clone(), None));
    }
    match containers::as_root() {
        Ok(AsRoot::Already) => Ok((scope.clone(), None)),
        Ok(AsRoot::Under(sudo)) => Ok((scope.without(containers::CRATE), Some(sudo))),
        Err(why) if mode == Mode::Local => {
            eprintln!("  SKIPPED {}'s tests: {why}. CI runs them.", containers::CRATE);
            Ok((scope.without(containers::CRATE), None))
        }
        Err(why) => Err(format!("{} needs runc and root in CI: {why}", containers::CRATE).into()),
    }
}

/// A throwaway Postgres when tests that need one are in scope (unless one is given), the scope to test, and the module
/// to leave out of it. Without Postgres a laptop leaves out those tests alone, loudly; CI fails.
fn database_for(scope: &Scope, mode: Mode) -> Result<(Option<Throwaway>, Scope, Option<&'static str>)> {
    let needed = scope.has(postgres::CRATE) || scope.has(postgres::CONTROL_PLANE);
    if !needed || std::env::var_os(postgres::URL_VAR).is_some() {
        return Ok((None, scope.clone(), None));
    }
    match Throwaway::start() {
        Ok(database) => Ok((Some(database), scope.clone(), None)),
        Err(error) => {
            let (scope, trips) = without_database(scope, mode, &error.to_string())?;
            Ok((None, scope, trips))
        }
    }
}

/// What of `scope` runs with no Postgres, for the reason `why`: nothing of the adapter's, and of the control plane's all
/// but the module answered. Said on a laptop, refused in CI.
fn without_database(scope: &Scope, mode: Mode, why: &str) -> Result<(Scope, Option<&'static str>)> {
    let trips = scope.has(postgres::CONTROL_PLANE).then_some(postgres::TRIP_TESTS);
    let adapters = scope.has(postgres::CRATE).then(|| format!("{}'s tests", postgres::CRATE));
    let counts = trips.map(|_| format!("{}'s counts of trips to the database", postgres::CONTROL_PLANE));
    let left: Vec<String> = adapters.into_iter().chain(counts).collect();
    let left = left.join(" and ");
    if mode == Mode::Ci {
        return Err(format!("{left} need Postgres in CI: {why}").into());
    }
    eprintln!("  SKIPPED {left}: {why}. CI runs them.");
    Ok((scope.without(postgres::CRATE), trips))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_a_module_wherever_it_is_in_a_tests_path() {
        assert_eq!(leaving_out(&[]), None);
        assert_eq!(
            leaving_out(&["with_runsc::", "delegation::on_systemd::"]).as_deref(),
            Some("not test(/with_runsc::/) and not test(/delegation::on_systemd::/)")
        );
    }
    fn crates(names: &[&str]) -> Scope {
        Scope::Packages(names.iter().map(|name| (*name).to_owned()).collect())
    }

    /// A laptop without Postgres still runs every other test of the control plane.
    #[test]
    fn without_postgres_a_laptop_leaves_out_the_adapter_and_the_control_planes_counts_alone() {
        let both = crates(&["weft-adapter-postgres", "weft-control-plane", "weft-domain"]);
        let (scope, left_out) = without_database(&both, Mode::Local, "no Postgres here").unwrap();
        assert_eq!(scope, crates(&["weft-control-plane", "weft-domain"]));
        assert_eq!(left_out, Some("database_trips_tests::"));

        let adapter = crates(&["weft-adapter-postgres"]);
        assert_eq!(without_database(&adapter, Mode::Local, "none").unwrap(), (crates(&[]), None));
    }

    #[test]
    fn without_postgres_ci_fails_and_says_what_needs_it() {
        for name in ["weft-adapter-postgres", "weft-control-plane"] {
            let refused = without_database(&crates(&[name]), Mode::Ci, "no Postgres here").unwrap_err();
            let said = refused.to_string();
            assert!(said.contains(name) && said.ends_with("need Postgres in CI: no Postgres here"), "{said}");
        }
    }

    /// What decides a call's trips is the control plane, the use cases and the Postgres adapter, in the workspace as it is.
    /// A crate that is new, or that needs another one, changes `Cargo.lock`, and that runs this test.
    #[test]
    fn a_change_to_what_decides_a_calls_trips_runs_the_counts_that_start_a_postgres() {
        let packages = crate::metadata::workspace_packages(crate::own_tree::whole()).unwrap();
        for changed in ["bins/control-plane/src/state.rs", "crates/application/src/lib.rs"]
            .into_iter()
            .chain(["crates/adapters/postgres/src/lib.rs"])
        {
            let plan = crate::affected::plan_for(&[changed.to_owned()], &packages);
            assert!(plan.rust.has(postgres::CONTROL_PLANE), "{changed}");
        }
    }

    /// The module `TRIP_TESTS` names is one the control plane has: renamed there alone, it would be left out nowhere.
    #[test]
    fn the_control_planes_counts_are_in_the_module_left_out() {
        let http = crate::own_tree::file("bins/control-plane/src/http/mod.rs");
        let module = postgres::TRIP_TESTS.trim_end_matches("::");
        assert!(std::fs::read_to_string(http).unwrap().contains(&format!("mod {module};")));
    }
}
