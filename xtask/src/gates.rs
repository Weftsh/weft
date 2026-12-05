//! The gates, in the order CI runs them. The first red gate stops the run: a failure costs no more minutes
//! than it has to.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use crate::affected::{self, Plan, Scope};
use crate::architecture::Architecture;
use crate::containers::{self, AsRoot};
use crate::metadata::{self, cargo};
use crate::postgres::{self, Throwaway};
use crate::specs::Specs;
use crate::{Result, dashboard, images, map, scan, site, web_rules};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A developer's machine: a gate whose tool is missing is skipped, loudly.
    Local,
    /// CI: every gate runs, and a missing tool is a failure.
    Ci,
}

/// Every gate on everything.
pub(crate) fn all(root: &Path, mode: Mode) -> Result {
    run_plan(root, mode, &Plan::EVERYTHING)
}

/// The gates on what changed since `base`. An unknown base, or a change to a global input, means everything.
pub(crate) fn affected(root: &Path, mode: Mode, base: Option<&str>) -> Result {
    let changed = match base {
        Some(base) => affected::changed_files(root, base)?,
        None => None,
    };
    let plan = match &changed {
        Some(files) => affected::plan_for(files, &metadata::workspace_packages(root)?),
        None => Plan::EVERYTHING,
    };
    describe(changed.as_deref(), &plan);
    run_plan(root, mode, &plan)
}

fn run_plan(root: &Path, mode: Mode, plan: &Plan) -> Result {
    let started = Instant::now();
    step("format", || run(root, &cargo(), &["fmt", "--all", "--check"]))?;
    step("static checks", || static_checks(root))?;
    step("clippy", || clippy(root, &plan.rust))?;
    step("tests", || tests(root, &plan.rust, mode))?;
    if plan.deny {
        step("licences, advisories, bans", || deny(root, mode))?;
    }
    if plan.specs.runs() {
        step("TLA+ specs", || check_specs(root, mode, &plan.specs))?;
    }
    if plan.site {
        step("marketing site", || site::gate(root, mode))?;
    }
    if plan.dashboard {
        step("dashboard", || dashboard::gate(root, mode))?;
    }
    println!("\nall gates green in {:.1}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn describe(changed: Option<&[String]>, plan: &Plan) {
    match changed {
        None => println!("plan: everything (no base commit to compare against)"),
        Some(files) => {
            let rust = match &plan.rust {
                Scope::Everything | Scope::AllBut(_) => "every crate (a global input changed)".to_owned(),
                Scope::Packages(names) if names.is_empty() => "no crate".to_owned(),
                Scope::Packages(names) => names.iter().cloned().collect::<Vec<_>>().join(", "),
            };
            println!("plan: {} changed file(s); clippy and tests on {rust}", files.len());
            println!(
                "      cargo-deny: {}; TLA+: {}; marketing site: {}; dashboard: {}",
                ran(plan.deny),
                ran(plan.specs.runs()),
                ran(plan.site),
                ran(plan.dashboard)
            );
        }
    }
}

const fn ran(yes: bool) -> &'static str {
    if yes { "runs" } else { "skipped, inputs unchanged" }
}

/// `cargo` arguments selecting the crates in `scope`, or `None` when there are none.
fn selection(scope: &Scope) -> Option<Vec<String>> {
    match scope {
        Scope::Everything => Some(vec!["--workspace".to_owned()]),
        Scope::AllBut(names) => Some(
            ["--workspace"]
                .into_iter()
                .chain(names.iter().flat_map(|n| ["--exclude", n]))
                .map(str::to_owned)
                .collect(),
        ),
        Scope::Packages(names) if names.is_empty() => None,
        Scope::Packages(names) => Some(names.iter().flat_map(|n| ["-p".to_owned(), n.clone()]).collect()),
    }
}

pub(crate) fn pre_commit(root: &Path) -> Result {
    step("format", || run(root, &cargo(), &["fmt", "--all", "--check"]))?;
    step("static checks", || static_checks(root))?;
    step("clippy", || clippy(root, &Scope::Everything))
}

pub(crate) fn static_checks(root: &Path) -> Result {
    let packages = metadata::workspace_packages(root)?;
    let files = scan::repo_files(root)?;
    let architecture = Architecture::load(root)?;
    let mut problems = architecture.violations(&packages);
    problems.extend(scan::forbidden_code(root, &files, &architecture.forbidden_code(&packages)));
    problems.extend(scan::oversized_files(root, &files));
    problems.extend(scan::secrets(root, &files));
    problems.extend(web_rules::violations(root, &files));
    problems.extend(packages.iter().filter(|p| p.description.is_none()).map(|p| {
        format!("{} has no `description` in its Cargo.toml: say in one line what it is for", p.name)
    }));
    if let Err(stale) = map::check_fresh(root) {
        problems.push(stale.to_string());
    }
    if problems.is_empty() {
        return Ok(());
    }
    for problem in &problems {
        eprintln!("  - {problem}");
    }
    Err(format!("{} static check(s) failed", problems.len()).into())
}

/// Every TLA+ model, as `cargo xtask specs` checks them.
pub(crate) fn specs(root: &Path, mode: Mode) -> Result {
    check_specs(root, mode, &Specs::All)
}

/// The models `which` asks for: every one, or those that reach a changed spec.
fn check_specs(root: &Path, mode: Mode, which: &Specs) -> Result {
    let models = match which {
        Specs::Skip => return skip("no spec changed"),
        Specs::All => Vec::new(),
        Specs::Touching(touched) => {
            let uses = crate::specs::uses(&crate::specs::sources(&root.join("specs/tla"))?);
            let models = crate::specs::models_touching(&uses, touched);
            if models.is_empty() {
                return skip("no model reaches the specs that changed");
            }
            println!("  models: {}", models.join(", "));
            models
        }
    };
    if !has_tool("java", &["-version"]) {
        return missing("java (for TLC)", mode);
    }
    let mut args = vec!["tools/check-specs.sh"];
    args.extend(models.iter().map(String::as_str));
    run(root, "bash", &args)
}

fn clippy(root: &Path, scope: &Scope) -> Result {
    let Some(selected) = selection(scope) else { return skip("no crate changed") };
    let mut args = vec!["clippy", "--all-targets", "--locked"];
    args.extend(selected.iter().map(String::as_str));
    args.extend(["--", "-D", "warnings"]);
    run(root, &cargo(), &args)
}

fn tests(root: &Path, scope: &Scope, mode: Mode) -> Result {
    let (database, scope) = database_for(scope, mode)?;
    let env: Vec<(&str, &str)> = database.iter().map(|db| (postgres::URL_VAR, db.url.as_str())).collect();
    let scope = images::scope_for(scope, mode)?;
    let (scope, sudo) = containers_for(&scope, mode)?;
    let containers = scope.has(containers::CRATE) || sudo.is_some();
    let leave_out: Vec<&str> =
        [snapshots_for(containers, mode)?, delegation_for(containers, mode)?].into_iter().flatten().collect();
    let selected = selection(&scope);
    if selected.is_none() && sudo.is_none() {
        return skip("no crate changed");
    }
    if let Some(selected) = selected {
        nextest(root, &selected, &env, mode, &leave_out)?;
    }
    if let Some(sudo) = sudo {
        // The container tests alone run under sudo, each binary as root.
        let variable = containers::runner_variable()?;
        let runc = ["-p".to_owned(), containers::CRATE.to_owned()];
        nextest(root, &runc, &[(variable.as_str(), sudo)], mode, &leave_out)?;
    }
    Ok(())
}

/// Whether to leave out the container tests that snapshot with CRIU, when the container tests run: a laptop that
/// cannot snapshot leaves them out, loudly; CI fails.
fn snapshots_for(containers: bool, mode: Mode) -> Result<Option<&'static str>> {
    if !containers {
        return Ok(None);
    }
    match containers::snapshots() {
        Ok(()) => Ok(None),
        Err(why) if mode == Mode::Local => {
            eprintln!("  SKIPPED {}'s snapshot tests: {why}. CI runs them.", containers::CRATE);
            Ok(Some(containers::SNAPSHOT_TESTS))
        }
        Err(why) => Err(format!("{}'s snapshot tests need CRIU in CI: {why}", containers::CRATE).into()),
    }
}

/// Whether to leave out the container tests of a cgroup systemd hands an agent that is not root, when the container
/// tests run: a machine without systemd 254 or later on cgroup v2 leaves them out, loudly; CI fails.
fn delegation_for(containers: bool, mode: Mode) -> Result<Option<&'static str>> {
    if !containers {
        return Ok(None);
    }
    match containers::delegation() {
        Ok(()) => Ok(None),
        Err(why) if mode == Mode::Local => {
            eprintln!(
                "  SKIPPED {}'s tests of cgroups systemd hands the agent: {why}. CI runs them.",
                containers::CRATE
            );
            Ok(Some(containers::DELEGATION_TESTS))
        }
        Err(why) => {
            Err(format!("{}'s tests of cgroups systemd hands the agent: {why}", containers::CRATE).into())
        }
    }
}

/// Runs the tests of `selected`, leaving out those whose names start with one of `skip`.
fn nextest(root: &Path, selected: &[String], env: &[(&str, &str)], mode: Mode, skip: &[&str]) -> Result {
    let selected: Vec<&str> = selected.iter().map(String::as_str).collect();
    let filter = (!skip.is_empty()).then(|| {
        skip.iter().map(|prefix| format!("not test(/^{prefix}/)")).collect::<Vec<_>>().join(" and ")
    });
    if has_tool(&cargo(), &["nextest", "--version"]) {
        let mut args = vec!["nextest", "run", "--locked", "--no-tests=pass", "--status-level", "fail"];
        args.extend(&selected);
        if let Some(filter) = &filter {
            args.extend(["-E", filter.as_str()]);
        }
        return run_with(root, &cargo(), &args, env);
    }
    if mode == Mode::Ci {
        return missing("cargo-nextest", mode);
    }
    eprintln!(
        "  cargo-nextest not installed: falling back to cargo test (install: cargo install cargo-nextest)"
    );
    let mut args = vec!["test", "--locked"];
    args.extend(&selected);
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

fn skip(why: &str) -> Result {
    println!("  skipped: {why}");
    Ok(())
}

fn deny(root: &Path, mode: Mode) -> Result {
    if !has_tool(&cargo(), &["deny", "--version"]) {
        return missing("cargo-deny", mode);
    }
    run(
        root,
        &cargo(),
        // cargo-deny 0.22 takes `--config` before the subcommand.
        &["deny", "--config", ".unslop/deny.toml", "--log-level", "error", "check"],
    )
}

pub(crate) fn missing(tool: &str, mode: Mode) -> Result {
    match mode {
        Mode::Ci => Err(format!("{tool} is required in CI and is not installed").into()),
        Mode::Local => {
            eprintln!("  SKIPPED: {tool} is not installed here. CI will run this gate.");
            Ok(())
        }
    }
}

fn step(name: &str, gate: impl FnOnce() -> Result) -> Result {
    println!("▶ {name}");
    let started = Instant::now();
    gate().map_err(|error| format!("gate `{name}` failed: {error}"))?;
    println!("✓ {name} ({:.1}s)", started.elapsed().as_secs_f64());
    Ok(())
}

pub(crate) fn run(root: &Path, program: &str, args: &[&str]) -> Result {
    run_with(root, program, args, &[])
}

fn run_with(root: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result {
    let status = Command::new(program).args(args).envs(env.iter().copied()).current_dir(root).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` exited with {status}", args.join(" ")).into())
    }
}

pub(crate) fn has_tool(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).output().is_ok_and(|output| output.status.success())
}
