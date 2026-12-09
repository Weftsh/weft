//! Fuzzing (decision 0117): cargo-fuzz runs each target in `crates/fuzz` under libFuzzer, through the shell in
//! `fuzz/`, which builds with the nightly toolchain pinned here and nothing else does. What it finds lands in
//! `fuzz/artifacts/<target>/`; each such input becomes a seed (`crates/fuzz/seeds/<target>/`), which every affected
//! run then runs, and the bug it found is fixed with a test that fails for its reason.
//!
//! Minutes per target, not seconds: this runs by hand or in the on-demand workflow (`.github/workflows/heavy.yml`),
//! never on a push.

use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::gates::{has_tool, run_with};

/// The nightly the fuzzers build with: libFuzzer's instrumentation takes flags only nightly accepts. Moved
/// deliberately, as the pinned stable is.
pub(crate) const TOOLCHAIN: &str = "nightly-2026-11-15";

/// How long each target runs when no `--time` is given.
const SECONDS: u64 = 300;

/// `cargo xtask fuzz [--time seconds] [target...]`: every target, or those named, each for its time.
pub(crate) fn run(root: &Path, args: &[String]) -> Result {
    let all = targets(root)?;
    let (seconds, chosen) = choose(args, &all)?;
    if !has_tool("rustup", &["run", TOOLCHAIN, "rustc", "--version"]) {
        return Err(format!(
            "the fuzzers build with {TOOLCHAIN}: rustup toolchain install {TOOLCHAIN} --profile minimal"
        )
        .into());
    }
    let toolchain = format!("+{TOOLCHAIN}");
    if !has_tool("cargo", &[&toolchain, "fuzz", "--version"]) {
        return Err("cargo-fuzz is not installed: cargo install --locked cargo-fuzz".into());
    }
    let verbose = Command::new("rustup").args(["run", TOOLCHAIN, "rustc", "-vV"]).output()?;
    let verbose = String::from_utf8_lossy(&verbose.stdout);
    let host = host_of(&verbose).ok_or_else(|| format!("{TOOLCHAIN}'s rustc -vV names no host"))?;
    // The shell builds what the workspace ships, at the versions it ships: its lockfile is the workspace's, which
    // cargo then adds libFuzzer to.
    std::fs::copy(root.join("Cargo.lock"), root.join("fuzz/Cargo.lock"))?;
    let mut failed = Vec::new();
    for target in &chosen {
        std::fs::create_dir_all(root.join(format!("fuzz/corpus/{target}")))?;
        // Built first, so a fuzzer that does not build is never taken for one that found something.
        let build = build_args(target, host);
        run_with(root, "cargo", &build.iter().map(String::as_str).collect::<Vec<_>>(), &[])
            .map_err(|error| format!("{target} did not build: {error}"))?;
        eprintln!("▶ fuzz {target} for {seconds} s");
        let args = run_args(target, host, seconds);
        if let Err(error) = run_with(root, "cargo", &args.iter().map(String::as_str).collect::<Vec<_>>(), &[])
        {
            eprintln!("✗ {target}: {error}");
            failed.push(target.clone());
        }
    }
    if failed.is_empty() {
        eprintln!("✓ every target kept its promises for {seconds} s each");
        return Ok(());
    }
    Err(format!(
        "{} broke a promise: the input is in fuzz/artifacts/<target>/ (`cargo +{TOOLCHAIN} fuzz fmt <target> <file>` \
         shows it). Keep it as a seed in crates/fuzz/seeds/<target>/, named for what it found, and fix it with a test \
         that fails for its reason",
        failed.join(", ")
    )
    .into())
}

/// The host the pinned nightly builds for, from `rustc -vV`. cargo-fuzz otherwise builds for the target its own
/// program was built for: one built for musl, as the prebuilt cargo-fuzz on GitHub's runner is, asks for a target the
/// sanitizer refuses and the nightly has no `core` for.
fn host_of(verbose: &str) -> Option<&str> {
    verbose.lines().find_map(|line| line.strip_prefix("host: ")).map(str::trim)
}

/// `cargo +nightly fuzz build` for `target`, optimised, for `host`.
fn build_args(target: &str, host: &str) -> Vec<String> {
    let toolchain = format!("+{TOOLCHAIN}");
    [toolchain.as_str(), "fuzz", "build", "-O", "--target", host, target].map(str::to_owned).to_vec()
}

/// `cargo +nightly fuzz run` for `target` for `seconds`: the first folder is where libFuzzer keeps what it finds new;
/// the seeds are read, never written.
fn run_args(target: &str, host: &str, seconds: u64) -> Vec<String> {
    let toolchain = format!("+{TOOLCHAIN}");
    let corpus = format!("fuzz/corpus/{target}");
    let seeds = format!("crates/fuzz/seeds/{target}");
    let time = format!("-max_total_time={seconds}");
    [
        toolchain.as_str(),
        "fuzz",
        "run",
        "-O",
        "--target",
        host,
        target,
        &corpus,
        &seeds,
        "--",
        &time,
        "-rss_limit_mb=2048",
        "-timeout=10",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The targets, by cargo-fuzz's binaries in the shell (a test in `crates/fuzz` holds them to its list).
fn targets(root: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(root.join("fuzz/fuzz_targets"))?
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.strip_suffix(".rs").map(str::to_owned))
        .collect();
    names.sort();
    Ok(names)
}

/// How long each runs and which run: `--time <seconds>`, then the targets named, or all of them.
pub(crate) fn choose(args: &[String], all: &[String]) -> Result<(u64, Vec<String>)> {
    let mut seconds = SECONDS;
    let mut named = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--time" {
            let given = args.next().ok_or("--time needs a number of seconds")?;
            seconds = given.parse().map_err(|_| format!("--time {given}: not a number of seconds"))?;
        } else if all.contains(arg) {
            named.push(arg.clone());
        } else {
            return Err(format!("no fuzz target {arg}: the targets are {}", all.join(", ")).into());
        }
    }
    Ok((seconds, if named.is_empty() { all.to_vec() } else { named }))
}

#[cfg(test)]
#[path = "fuzz_tests.rs"]
mod tests;
