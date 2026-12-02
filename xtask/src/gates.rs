//! The gates, in the order CI runs them. The first red gate stops the run: a failure costs no more minutes
//! than it has to.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use crate::affected::{self, Plan, Scope};
use crate::architecture::Architecture;
use crate::metadata::{self, cargo};
use crate::{Result, map, scan};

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
    if plan.features() {
        step("features (Cucumber)", || {
            run(root, &cargo(), &["run", "--locked", "-q", "-p", affected::FEATURES])
        })?;
    }
    if plan.deny {
        step("licences, advisories, bans", || deny(root, mode))?;
    }
    if plan.specs {
        step("TLA+ specs", || specs(root, mode))?;
    }
    println!("\nall gates green in {:.1}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn describe(changed: Option<&[String]>, plan: &Plan) {
    match changed {
        None => println!("plan: everything (no base commit to compare against)"),
        Some(files) => {
            let rust = match &plan.rust {
                Scope::Everything => "every crate (a global input changed)".to_owned(),
                Scope::Packages(names) if names.is_empty() => "no crate".to_owned(),
                Scope::Packages(names) => names.iter().cloned().collect::<Vec<_>>().join(", "),
            };
            println!("plan: {} changed file(s); clippy and tests on {rust}", files.len());
            println!(
                "      features: {}; cargo-deny: {}; TLA+: {}",
                ran(plan.features()),
                ran(plan.deny),
                ran(plan.specs)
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
    let mut problems = Architecture::load(root)?.violations(&packages);
    problems.extend(scan::oversized_files(root, &files));
    problems.extend(scan::secrets(root, &files));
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

pub(crate) fn specs(root: &Path, mode: Mode) -> Result {
    if !has_tool("java", &["-version"]) {
        return missing("java (for TLC)", mode);
    }
    run(root, "bash", &["tools/check-specs.sh"])
}

fn clippy(root: &Path, scope: &Scope) -> Result {
    let Some(selected) = selection(scope) else { return skip("no crate changed") };
    let mut args = vec!["clippy", "--all-targets", "--locked"];
    args.extend(selected.iter().map(String::as_str));
    args.extend(["--", "-D", "warnings"]);
    run(root, &cargo(), &args)
}

fn tests(root: &Path, scope: &Scope, mode: Mode) -> Result {
    let Some(selected) = selection(scope) else { return skip("no crate changed") };
    let selected: Vec<&str> = selected.iter().map(String::as_str).collect();
    if has_tool(&cargo(), &["nextest", "--version"]) {
        let mut args = vec!["nextest", "run", "--locked", "--no-tests=pass", "--status-level", "fail"];
        args.extend(&selected);
        return run(root, &cargo(), &args);
    }
    if mode == Mode::Ci {
        return missing("cargo-nextest", mode);
    }
    eprintln!(
        "  cargo-nextest not installed: falling back to cargo test (install: cargo install cargo-nextest)"
    );
    let mut args = vec!["test", "--locked"];
    args.extend(&selected);
    run(root, &cargo(), &args)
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

fn missing(tool: &str, mode: Mode) -> Result {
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

fn run(root: &Path, program: &str, args: &[&str]) -> Result {
    let status = Command::new(program).args(args).current_dir(root).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` exited with {status}", args.join(" ")).into())
    }
}

fn has_tool(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).output().is_ok_and(|output| output.status.success())
}
