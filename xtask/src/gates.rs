//! The gates, in the order CI runs them. The first red gate stops the run: a failure costs no more minutes
//! than it has to.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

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

pub(crate) fn all(root: &Path, mode: Mode) -> Result {
    let started = Instant::now();
    step("format", || run(root, &cargo(), &["fmt", "--all", "--check"]))?;
    step("static checks", || static_checks(root))?;
    step("clippy", || clippy(root))?;
    step("tests", || tests(root, mode))?;
    step("licences, advisories, bans", || deny(root, mode))?;
    step("TLA+ specs", || specs(root, mode))?;
    println!("\nall gates green in {:.1}s", started.elapsed().as_secs_f64());
    Ok(())
}

pub(crate) fn pre_commit(root: &Path) -> Result {
    step("format", || run(root, &cargo(), &["fmt", "--all", "--check"]))?;
    step("static checks", || static_checks(root))?;
    step("clippy", || clippy(root))
}

pub(crate) fn static_checks(root: &Path) -> Result {
    let packages = metadata::workspace_packages(root)?;
    let files = scan::repo_files(root)?;
    let mut problems = Architecture::load(root)?.violations(&packages);
    problems.extend(scan::oversized_files(root, &files));
    problems.extend(scan::secrets(root, &files));
    problems.extend(packages.iter().filter(|p| p.description.is_none()).map(|p| {
        format!(
            "{} has no `description` in its Cargo.toml: say in one line what it is for",
            p.name
        )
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

fn clippy(root: &Path) -> Result {
    run(
        root,
        &cargo(),
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    )
}

fn tests(root: &Path, mode: Mode) -> Result {
    if has_tool(&cargo(), &["nextest", "--version"]) {
        return run(
            root,
            &cargo(),
            &["nextest", "run", "--workspace", "--locked", "--no-tests=pass"],
        );
    }
    if mode == Mode::Ci {
        return missing("cargo-nextest", mode);
    }
    eprintln!(
        "  cargo-nextest not installed: falling back to cargo test (install: cargo install cargo-nextest)"
    );
    run(root, &cargo(), &["test", "--workspace", "--locked"])
}

fn deny(root: &Path, mode: Mode) -> Result {
    if !has_tool(&cargo(), &["deny", "--version"]) {
        return missing("cargo-deny", mode);
    }
    run(
        root,
        &cargo(),
        // cargo-deny 0.22 takes `--config` before the subcommand.
        &[
            "deny",
            "--config",
            ".unslop/deny.toml",
            "--log-level",
            "error",
            "check",
        ],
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
    Command::new(program)
        .args(args)
        .output()
        .is_ok_and(|output| output.status.success())
}
