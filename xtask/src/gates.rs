//! The gates, in the order CI runs them. The first red gate stops the run: a failure costs no more minutes
//! than it has to. Each gate has the machine to itself (`tlc.rs` says why), but for Semgrep and the web lint, each a
//! few seconds of one processor, which run beside clippy and the tests. CI splits independent legs across runners
//! (`--leg rust|site|dashboard`); a required `gates` job aggregates them (decision 0208).

use std::path::Path;
use std::process::Command;
use std::time::{Instant, SystemTime};

use crate::affected::{self, Plan, Scope};
use crate::architecture::Architecture;
use crate::metadata::{self, cargo};
use crate::specs::Specs;
use crate::{
    Result, app_sdk, astro_css, changelog, coverage, dashboard, map, migrations, rule_pack, rust_tests, scan,
    semgrep, site, tlc, web_graph, web_lint, web_rules,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A developer's machine: a gate whose tool is missing is skipped, loudly.
    Local,
    /// CI: every gate runs, and a missing tool is a failure.
    Ci,
}

/// Which gates a `ci` / `affected` / `gates` run carries out. CI runs legs side by side; a laptop runs `All`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leg {
    /// Every gate, in order (local `gates` / `affected`, and CI without `--leg`).
    All,
    /// Format, static checks, clippy, tests, Semgrep, web lint, deny, TLC, app SDK, coverage.
    Rust,
    /// The marketing site's Playwright and Lighthouse gate alone.
    Site,
    /// The dashboard's Playwright gate alone.
    Dashboard,
}

impl Leg {
    pub(crate) fn parse(name: &str) -> Result<Self> {
        match name {
            "all" => Ok(Self::All),
            "rust" => Ok(Self::Rust),
            "site" => Ok(Self::Site),
            "dashboard" => Ok(Self::Dashboard),
            other => Err(format!("unknown --leg {other:?}: want all, rust, site or dashboard").into()),
        }
    }
}

/// Every gate on everything.
pub(crate) fn all(root: &Path, mode: Mode) -> Result {
    run_plan(root, mode, &Plan::EVERYTHING, Leg::All)
}

/// The gates on what changed since `base`. An unknown base, or a change to a global input, means everything.
pub(crate) fn affected(root: &Path, mode: Mode, base: Option<&str>, leg: Leg) -> Result {
    let changed = match base {
        Some(base) => affected::changed_files(root, base)?,
        None => None,
    };
    let plan = match &changed {
        Some(files) => affected::plan_for(files, &metadata::workspace_packages(root)?),
        None => Plan::EVERYTHING,
    };
    describe(changed.as_deref(), &plan, leg);
    // Changelog and migration edits are plan-wide: every CI leg checks them so a skipped browser leg cannot hide one.
    if let Some(why) = changed.as_deref().and_then(changelog::missing) {
        return Err(why.into());
    }
    if let (Some(base), Some(_)) = (base, &changed) {
        let edits = migrations::edited(root, base)?;
        if !edits.is_empty() {
            return Err(edits.join("\n").into());
        }
    }
    run_plan(root, mode, &plan, leg)
}

fn run_plan(root: &Path, mode: Mode, plan: &Plan, leg: Leg) -> Result {
    let started = Instant::now();
    let rust = matches!(leg, Leg::All | Leg::Rust);
    let site_leg = matches!(leg, Leg::All | Leg::Site);
    let dashboard_leg = matches!(leg, Leg::All | Leg::Dashboard);
    // When the rust tests just built the control plane, the dashboard reuses it (decision's CI budget). A dashboard
    // leg alone has no such clock: `now` forces its own build.
    let mut tests_started = SystemTime::now();

    if rust {
        step("format", || run(root, &cargo(), &["fmt", "--all", "--check"]))?;
        step("static checks", || static_checks(root))?;
        step("Rust rule pack", || rule_pack::check(root, mode))?;
        // Beside clippy and the tests, and waited for after them: seconds of one processor, and in CI the time it takes
        // to install itself, which on its own would cost a run that much (decision 0119).
        let semgrep = if plan.semgrep.runs() {
            step("Semgrep, started", || semgrep::start(root, mode, &plan.semgrep))?
        } else {
            None
        };
        // The same for ESLint and Prettier, whose rule broken or file out of layout then fails before the browsers start.
        let web_lint =
            if plan.web_lint { step("web lint, started", || web_lint::start(root, mode))? } else { None };
        step("clippy", || clippy(root, &plan.rust))?;
        // On every run: a dependency goes unused when code stops using it as often as when a manifest changes.
        step("unused dependencies", || machete(root, mode))?;
        // The crates held to a coverage floor run their tests once, measured, in the last gate (decision 0113).
        let measured = coverage::chosen(root, mode, &plan.measure)?;
        let names = measured.iter().map(|c| c.name.clone()).collect();
        tests_started = SystemTime::now();
        step("tests", || rust_tests::tests(root, &plan.rust.without_all(&names), mode))?;
        if semgrep.is_some() {
            step("Semgrep", || semgrep::finish(semgrep))?;
        }
        if web_lint.is_some() {
            step("web lint", || web_lint::finish(web_lint))?;
        }
        if plan.deny {
            step("licences, advisories, bans", || deny(root, mode))?;
        }
        // On a machine of its own: beside the browser features, TLC slowed them 2.3 times on CI's runner.
        if plan.specs.runs() {
            step("TLA+ specs", || tlc::check(root, mode, &plan.specs))?;
        }
        if plan.app_sdk {
            step("app SDK", || app_sdk::gate(root, mode))?;
        }
        // Last on the rust leg: in CI it builds the workspace's crates again, instrumented.
        if !measured.is_empty() {
            step("coverage", || coverage::gate(root, mode, &measured))?;
        }
    }

    if site_leg {
        if let Some(pages) = &plan.site {
            step("marketing site", || site::gate(root, mode, pages))?;
        } else if leg == Leg::Site {
            println!("  skipped: marketing site inputs unchanged");
        }
    }
    if dashboard_leg {
        if plan.dashboard {
            step("dashboard", || dashboard::gate(root, mode, tests_started))?;
        } else if leg == Leg::Dashboard {
            println!("  skipped: dashboard inputs unchanged");
        }
    }
    println!("\nall gates green in {:.1}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn describe(changed: Option<&[String]>, plan: &Plan, leg: Leg) {
    let leg_name = match leg {
        Leg::All => "all",
        Leg::Rust => "rust",
        Leg::Site => "site",
        Leg::Dashboard => "dashboard",
    };
    match changed {
        None => println!("plan: everything (no base commit to compare against); leg {leg_name}"),
        Some(files) => {
            let rust = match &plan.rust {
                Scope::Everything | Scope::AllBut(_) => "every crate (a global input changed)".to_owned(),
                Scope::Packages(names) if names.is_empty() => "no crate".to_owned(),
                Scope::Packages(names) => names.iter().cloned().collect::<Vec<_>>().join(", "),
            };
            println!("plan: {} changed file(s); clippy and tests on {rust}; leg {leg_name}", files.len());
            println!(
                "      Semgrep: {}; cargo-deny: {}; TLA+: {}; web lint: {}; app SDK: {}; marketing site: {}; \
                 dashboard: {}",
                ran(plan.semgrep.runs()),
                ran(plan.deny),
                ran(plan.specs.runs()),
                ran(plan.web_lint),
                ran(plan.app_sdk),
                ran(plan.site.is_some()),
                ran(plan.dashboard)
            );
        }
    }
}

const fn ran(yes: bool) -> &'static str {
    if yes { "runs" } else { "skipped, inputs unchanged" }
}

pub(crate) fn pre_commit(root: &Path) -> Result {
    step("format", || run(root, &cargo(), &["fmt", "--all", "--check"]))?;
    step("static checks", || static_checks(root))?;
    step("Rust rule pack", || rule_pack::check(root, Mode::Local))?;
    // ESLint, Prettier and Unslop's TypeScript packs when the commit holds a web file, beside clippy, which takes longer.
    let web_lint = if staged(root)?.iter().any(|file| file.starts_with("web/")) {
        step("web lint, started", || web_lint::start(root, Mode::Local))?
    } else {
        None
    };
    step("clippy", || clippy(root, &Scope::Everything))?;
    if web_lint.is_some() {
        step("web lint", || web_lint::finish(web_lint))?;
    }
    Ok(())
}

/// The files the commit being made holds.
fn staged(root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git").args(["diff", "--cached", "--name-only"]).current_dir(root).output()?;
    if !output.status.success() {
        return Err(format!("`git diff --cached` exited with {}", output.status).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect())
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
    problems.extend(crate::css_layers::violations(root, &files));
    problems.extend(astro_css::violations(root, &files));
    problems.extend(web_graph::violations(root, &files));
    problems.extend(crate::workflows::shape(root));
    problems.extend(crate::deploy_scripts::shape(root));
    problems.extend(crate::upgrade_wiring::shape(root));
    problems.extend(crate::tools_proxy::shape(root));
    problems.extend(crate::tools_schema::shape(root));
    problems.extend(crate::tool_hosts::shape(root));
    problems.extend(crate::posthog::shape(root));
    problems.extend(crate::site_cli::shape(root));
    problems.extend(crate::site_prose::shape(root));
    problems.extend(crate::site_buttons::shape(root, &files));
    problems.extend(crate::orphan_kills::shape(root, &files));
    problems.extend(crate::public_leaks::shape(root, &files));
    problems.extend(crate::cursor_paths::shape(root, &files));
    problems.extend(crate::mcp_hop::shape(root, &files));
    problems.extend(crate::hygiene_root::shape(root));
    problems.extend(crate::team_sql::shape(root));
    problems.extend(crate::security::shape(root, &files));
    problems.extend(changelog::shape(root));
    problems.extend(migrations::shape(root));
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
    tlc::check(root, mode, &Specs::All)
}

fn clippy(root: &Path, scope: &Scope) -> Result {
    let Some(selected) = rust_tests::selection(scope) else { return skip("no crate changed") };
    let mut args = vec!["clippy", "--all-targets", "--locked"];
    args.extend(selected.iter().map(String::as_str));
    args.extend(["--", "-D", "warnings"]);
    run(root, &cargo(), &args)
}

pub(crate) fn skip(why: &str) -> Result {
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

/// A crate that declares a dependency it never uses (decision 0126): read from the sources, in under a second.
fn machete(root: &Path, mode: Mode) -> Result {
    // cargo-machete takes itself for a cargo subcommand only where `CARGO_PKG_NAME` is unset, and `cargo xtask` (a
    // `cargo run`) sets it for everything xtask starts: with it, `machete` and every flag read as folders to search.
    let machete = |args: &[&str]| {
        let mut command = Command::new(cargo());
        command.arg("machete").args(args).env_remove("CARGO_PKG_NAME").current_dir(root);
        command
    };
    if !machete(&["--version"]).output().is_ok_and(|output| output.status.success()) {
        return missing("cargo-machete", mode);
    }
    if machete(&[]).status()?.success() {
        Ok(())
    } else {
        Err("a crate declares a dependency it never uses: remove it, or say why under \
             [package.metadata.cargo-machete] in its Cargo.toml (decision 0126)"
            .into())
    }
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

fn step<T>(name: &str, gate: impl FnOnce() -> Result<T>) -> Result<T> {
    println!("▶ {name}");
    let started = Instant::now();
    let done = gate().map_err(|error| format!("gate `{name}` failed: {error}"))?;
    println!("✓ {name} ({:.1}s)", started.elapsed().as_secs_f64());
    Ok(done)
}

pub(crate) fn run(root: &Path, program: &str, args: &[&str]) -> Result {
    run_with(root, program, args, &[])
}

pub(crate) fn run_with(root: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result {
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
