//! Clean build time, held to the PRD's bar (decision 0163): a change that makes the workspace take more than a tenth
//! longer to build from nothing needs a maintainer's sign-off. The change's base and its tree are each built clean, one
//! after the other on the same machine, each with the toolchain its own rust-toolchain.toml pins, and their times
//! compared: one runner differs from the next by more than a tenth, so a time is only ever held to one taken beside it.
//! A tree over the line is measured once more, base and tree again, and judged by the sums, so that one slow build on
//! a shared machine does not stop a change on its own.
//!
//! Two clean builds take minutes: `.github/workflows/build-time.yml` runs this beside CI only for a change to what the
//! build compiles with, and `cargo xtask build-time --base <commit>` runs it by hand.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use crate::Result;

/// How much longer than its base a tree may take to build clean without a sign-off (PRD, "Build speed rules").
const LIMIT: f64 = 0.10;

/// The trailer a commit pushed to main carries when a maintainer has agreed to a slower clean build, with who and why.
const TRAILER: &str = "build-time-signed-off-by:";

/// What `cargo xtask` was started with that would build a tree with another tree's toolchain, or somewhere else.
pub(crate) const INHERITED: [&str; 9] = [
    "RUSTUP_TOOLCHAIN",
    "RUSTUP_TOOLCHAIN_SOURCE",
    "CARGO",
    "RUSTC",
    "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER",
    "RUSTDOC",
    "CARGO_TARGET_DIR",
    "CARGO_BUILD_TARGET_DIR",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Within,
    Over,
}

/// Where the change comes from, which says what may sign it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// Pushed to main, which only maintainers (and agents working for one) can do: a trailer in its commits counts.
    Push,
    /// A pull request, whose author writes its commits: only a label, which only a maintainer can add, counts.
    PullRequest,
}

/// How much longer (or, below nothing, shorter) the tree took than its base, over all their measurements.
pub(crate) fn growth(base: &[f64], tree: &[f64]) -> f64 {
    let base: f64 = base.iter().sum();
    if base > 0.0 { tree.iter().sum::<f64>() / base - 1.0 } else { 0.0 }
}

pub(crate) fn verdict(base: &[f64], tree: &[f64]) -> Verdict {
    let base_sum: f64 = base.iter().sum();
    if base_sum > 0.0 && tree.iter().sum::<f64>() > base_sum * (1.0 + LIMIT) {
        Verdict::Over
    } else {
        Verdict::Within
    }
}

/// The sign-offs in commit messages (`git log --format=%B`): each line that starts with the trailer and names someone.
pub(crate) fn sign_offs(log: &str) -> Vec<String> {
    log.lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let named = line.get(..TRAILER.len()).filter(|head| head.eq_ignore_ascii_case(TRAILER))?;
            let who = line.get(named.len()..)?.trim();
            (!who.is_empty()).then(|| who.to_owned())
        })
        .collect()
}

/// Who signed the change off, if anyone may have: the label on a pull request, a trailer or the label on a push.
pub(crate) fn signed_off(log: &str, label: Option<&str>, source: Source) -> Option<String> {
    let label = label.map(str::to_owned);
    match source {
        Source::PullRequest => label,
        Source::Push => {
            label.or_else(|| sign_offs(log).first().map(|who| format!("Build-time-signed-off-by: {who}")))
        }
    }
}

/// `cargo xtask build-time --base <commit> [--pull-request] [--signed-off <why>]`.
pub(crate) fn run(root: &Path, args: &[String]) -> Result {
    let value =
        |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str);
    let Some(base) = value("--base") else {
        return Err("--base <commit> names what this tree's clean build is held to".into());
    };
    let source = if args.iter().any(|a| a == "--pull-request") { Source::PullRequest } else { Source::Push };
    let scratch = std::env::temp_dir().join(format!("weft-build-time-{}", std::process::id()));
    let worktree = scratch.join("base");
    let path = worktree.to_string_lossy().into_owned();
    git(root, &["worktree", "add", "--quiet", "--detach", &path, base])?;
    let measured = measure(root, &worktree, &scratch.join("target"));
    // The base's checkout goes whatever happened, with every build it made.
    let _ = git(root, &["worktree", "remove", "--force", &path]);
    let _ = std::fs::remove_dir_all(&scratch);
    let (bases, trees) = measured?;
    let change = growth(&bases, &trees) * 100.0;
    println!("  {base}: {}; this tree: {} ({change:+.1}%)", seconds(&bases), seconds(&trees));
    if verdict(&bases, &trees) == Verdict::Within {
        println!("  within a tenth of its base's clean build (decision 0163)");
        return Ok(());
    }
    let log = git_output(root, &["log", "--format=%B%x1e", &format!("{base}..HEAD")])?;
    match signed_off(&log, value("--signed-off"), source) {
        Some(who) => {
            println!("  {change:.1}% longer than its base, and signed off: {who}");
            Ok(())
        }
        None => Err(format!(
            "this tree builds clean {change:.1}% slower than {base}, more than the tenth the PRD allows: make it \
             cheaper, or have a maintainer sign it off (a `Build-time-signed-off-by: <who>, <why>` trailer on a \
             push to main, the `build-time-signed-off` label on a pull request; decision 0163)"
        )
        .into()),
    }
}

/// Each tree built clean once, and both once more when the tree is over the line.
fn measure(root: &Path, base: &Path, target: &Path) -> Result<(Vec<f64>, Vec<f64>)> {
    for tree in [base, root] {
        cargo(tree, target, &["fetch", "--locked"])?;
    }
    let mut bases = vec![build(base, target, "the base")?];
    let mut trees = vec![build(root, target, "this tree")?];
    if verdict(&bases, &trees) == Verdict::Over {
        println!("  over the line on the first measurement: building both again");
        bases.push(build(base, target, "the base")?);
        trees.push(build(root, target, "this tree")?);
    }
    Ok((bases, trees))
}

/// The seconds `cargo build --workspace` takes in `tree` from nothing, said as `which`.
fn build(tree: &Path, target: &Path, which: &str) -> Result<f64> {
    let _ = std::fs::remove_dir_all(target);
    let started = Instant::now();
    cargo(tree, target, &["build", "--workspace", "--locked", "--quiet"])?;
    let took = started.elapsed().as_secs_f64();
    println!("    {which}: {took:.1} s");
    let _ = std::fs::remove_dir_all(target);
    Ok(took)
}

/// cargo in `tree`, with the toolchain its rust-toolchain.toml pins (installed if this machine lacks it).
fn cargo(tree: &Path, target: &Path, args: &[&str]) -> Result {
    let pinned = std::fs::read_to_string(tree.join("rust-toolchain.toml"))?;
    let channel = pinned
        .lines()
        .find_map(|line| line.trim().strip_prefix("channel = \"")?.strip_suffix('"'))
        .ok_or_else(|| format!("{} pins no channel", tree.join("rust-toolchain.toml").display()))?;
    let mut command = Command::new("rustup");
    for name in INHERITED {
        command.env_remove(name);
    }
    if !command.args(["toolchain", "install", channel, "--profile", "minimal"]).output()?.status.success() {
        return Err(format!("rustup could not install {channel}").into());
    }
    let mut command = Command::new("rustup");
    for name in INHERITED {
        command.env_remove(name);
    }
    let status = command
        .args(["run", channel, "cargo"])
        .args(args)
        .env("CARGO_TARGET_DIR", target)
        .current_dir(tree)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`cargo {}` failed in {}", args.join(" "), tree.display()).into())
    }
}

fn seconds(each: &[f64]) -> String {
    each.iter().map(|s| format!("{s:.1} s")).collect::<Vec<_>>().join(" and ")
}

fn git(root: &Path, args: &[&str]) -> Result {
    git_output(root, args).map(drop)
}

fn git_output(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!("`git {}`: {}", args.join(" "), String::from_utf8_lossy(&output.stderr).trim()).into())
    }
}

#[cfg(test)]
#[path = "build_time_tests.rs"]
mod tests;
