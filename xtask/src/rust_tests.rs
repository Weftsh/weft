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
use crate::{Result, images};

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
    let (database, scope) = database_for(scope, mode)?;
    let scope = images::scope_for(scope, mode)?;
    let (scope, sudo) = containers_for(&scope, mode)?;
    let containers = scope.has(containers::CRATE) || sudo.is_some();
    let leave_out = [
        left_out(containers, mode, containers::snapshots, containers::SNAPSHOT_TESTS, "snapshot tests")?,
        left_out(containers, mode, containers::delegation, containers::DELEGATION_TESTS, DELEGATION)?,
        left_out(containers, mode, containers::gvisor, containers::GVISOR_TESTS, "tests under gVisor")?,
    ]
    .into_iter()
    .flatten()
    .collect();
    Ok(Prepared { database, plain: selection(&scope), sudo, leave_out })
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
            nextest(root, selected, &env, mode, how, &self.leave_out)?;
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

/// The plain tests of `scope` that fall in `part`: nextest puts each test in one part by a hash of its name, so the
/// parts together run every test, and each once.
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
fn leaving_out(skip: &[&str]) -> Option<String> {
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
        How::Part(_) => return Err("a part of the tests needs cargo-nextest".into()),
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

/// A throwaway Postgres when the Postgres adapter's tests are in scope (unless one is given), and the scope
/// to test. Without Postgres a laptop leaves that crate out, loudly; CI fails.
fn database_for(scope: &Scope, mode: Mode) -> Result<(Option<Throwaway>, Scope)> {
    if !scope.has(postgres::CRATE) || std::env::var_os(postgres::URL_VAR).is_some() {
        return Ok((None, scope.clone()));
    }
    match Throwaway::start() {
        Ok(database) => Ok((Some(database), scope.clone())),
        Err(error) if mode == Mode::Local => {
            eprintln!("  SKIPPED {}'s tests: {error}. CI runs them.", postgres::CRATE);
            Ok((None, scope.without(postgres::CRATE)))
        }
        Err(error) => Err(format!("{} needs Postgres in CI: {error}", postgres::CRATE).into()),
    }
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
}
