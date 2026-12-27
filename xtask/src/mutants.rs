//! Mutation testing on the domain (decision 0114): cargo-mutants changes the domain's code one small way at a time
//! (a `>` made `>=`, a function's answer made a constant, a match arm taken out) and runs the domain's own tests
//! against each change. A change no test notices is a missed mutant: a line the tests run without checking what it
//! does. The score is the share of the changes that build which the tests catch, a timeout counting as caught; the
//! PRD holds it at 70% or more.
//!
//! Thousands of mutants, each a build and a test run, take hours: this runs by hand or in the heavy suites
//! (`.github/workflows/heavy.yml`), never on a push. `--plan` counts them and says how many parts that makes,
//! `--shard k/n` runs one part, so several machines share a run, and `--judge` reads the parts back and judges
//! them together (decision 1481).

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Result;
use crate::gates::{command, has_tool, run_with};

/// The least share of the domain's mutants its tests must catch (PRD, "Quality gates").
const FLOOR: f64 = 70.0;

/// The crate mutated: the one the PRD names.
const CRATE: &str = "weft-domain";

/// How many mutants one part tries. `heavy.yml` gives a part 120 minutes, and this many take 45 to 80 of them,
/// whichever of its runners GitHub gives (decision 1481).
const PER_PART: usize = 400;

/// The most jobs GitHub makes of one matrix.
const MOST_PARTS: usize = 256;

/// Mutants tried at once, and tests run at once for each.
const JOBS: usize = 4;
const TESTS_AT_ONCE: usize = 4;

/// The memory one test may fill: a mutant can make a loop that adds to a list for ever, and it took the whole runner
/// with it. The unmutated tests pass under a quarter of it. (`--data`, not `--as`: that one counts what malloc sets
/// aside for each thread and never fills, and a test of several threads failed under it now and then.)
const CEILING_MB: usize = 512;

/// What the tests made of the mutants in one or more runs.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Outcomes {
    pub(crate) caught: u64,
    pub(crate) missed: Vec<String>,
    pub(crate) timeouts: u64,
    pub(crate) unviable: u64,
}

impl Outcomes {
    /// The share of the mutants that build which the tests caught, timeouts counted as caught; all of them when
    /// none built.
    pub(crate) fn score(&self) -> f64 {
        let caught = self.caught + self.timeouts;
        let judged = caught + self.missed.len() as u64;
        if judged == 0 { 100.0 } else { 100.0 * caught as f64 / judged as f64 }
    }

    fn add(&mut self, other: Self) {
        self.caught += other.caught;
        self.missed.extend(other.missed);
        self.timeouts += other.timeouts;
        self.unviable += other.unviable;
    }
}

/// `cargo xtask mutants [--shard k/n] [--jobs n] [--out dir]`, `cargo xtask mutants --plan`, or
/// `cargo xtask mutants --judge dir...`.
pub(crate) fn run(root: &Path, args: &[String]) -> Result {
    if args.first().is_some_and(|flag| flag == "--judge") {
        let dirs: Vec<PathBuf> = args.iter().skip(1).map(PathBuf::from).collect();
        if dirs.is_empty() {
            return Err("--judge needs the folders cargo-mutants wrote".into());
        }
        return judge(&dirs);
    }
    if !has_tool("cargo", &["mutants", "--version"]) {
        return Err("cargo-mutants is not installed: cargo install --locked cargo-mutants".into());
    }
    if args.first().is_some_and(|flag| flag == "--plan") {
        println!("{}", planned(count(root)?)?);
        return Ok(());
    }
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let out = value("--out").map_or_else(|| root.join("target/mutants"), PathBuf::from);
    let jobs = value("--jobs").cloned().unwrap_or_else(|| JOBS.to_string());
    let out_arg = out.to_string_lossy().into_owned();
    let mut cargo = vec!["mutants", "-p", CRATE, "--test-tool", "nextest", "-j", &jobs, "--output", &out_arg];
    if let Some(shard) = value("--shard") {
        // Every nth one, and not a run of files each: the parts then take about as long as each other.
        cargo.extend(["--sharding", "round-robin", "--shard", shard.as_str()]);
    }
    // cargo-mutants exits 2 when a mutant is missed and 3 when one times out: what counts is the score, judged
    // below from what it wrote. A baseline that fails (the tests failing unmutated) is said there too.
    let env = env();
    let env: Vec<(&str, &str)> = env.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    if let Err(error) = run_with(root, "cargo", &cargo, &env) {
        eprintln!("{error}: judging what it wrote");
    }
    // One part of a run is not judged alone: its mutants are not all the domain's, and a part may hold the weak
    // ones. `--judge` sums the parts.
    if value("--shard").is_some() {
        read(&[out]).map(|all| {
            say(&all);
        })
    } else {
        judge(&[out])
    }
}

/// What cargo-mutants and the tests it starts run with. Each mutant changes one line, and a build that starts from the
/// one before takes a quarter of the time of a whole one, which CI's jobs otherwise make.
fn env() -> Vec<(String, String)> {
    let mut env = vec![
        ("CARGO_INCREMENTAL".to_owned(), "1".to_owned()),
        ("NEXTEST_TEST_THREADS".to_owned(), TESTS_AT_ONCE.to_string()),
    ];
    // Cargo's own way to start a test through another program, so that the compilers stay without a ceiling.
    if cfg!(target_os = "linux") {
        let host = format!("{}_unknown_linux_gnu", std::env::consts::ARCH).to_uppercase();
        env.push((
            format!("CARGO_TARGET_{host}_RUNNER"),
            format!("prlimit --data={}", CEILING_MB * 1024 * 1024),
        ));
    }
    env
}

/// How many mutants the crate has now.
fn count(root: &Path) -> Result<usize> {
    let listed = command(root, "cargo", &["mutants", "-p", CRATE, "--list", "--json"], &[])?.output()?;
    if !listed.status.success() {
        return Err(format!("cargo mutants --list: {}", String::from_utf8_lossy(&listed.stderr)).into());
    }
    let mutants: Vec<Value> = serde_json::from_slice(&listed.stdout)?;
    Ok(mutants.len())
}

/// The parts `count` mutants take, none of them holding more than a part has the time for.
fn parts(count: usize) -> Result<usize> {
    let parts = count.div_ceil(PER_PART);
    if parts == 0 || parts > MOST_PARTS {
        let fit = MOST_PARTS * PER_PART;
        return Err(
            format!("{CRATE} has {count} mutants, and from 1 to {fit} fit in the parts of one run").into()
        );
    }
    Ok(parts)
}

/// The outputs `heavy.yml` makes its parts of.
fn planned(count: usize) -> Result<String> {
    let of = parts(count)?;
    let parts: Vec<String> = (0..of).map(|part| part.to_string()).collect();
    eprintln!("{CRATE} has {count} mutants: {of} parts of at most {PER_PART}");
    Ok(format!("of={of}\nparts=[{}]", parts.join(",")))
}

/// Reads each folder's `outcomes.json` and holds their sum to the floor.
fn judge(dirs: &[PathBuf]) -> Result {
    let all = read(dirs)?;
    let score = say(&all);
    if score < FLOOR {
        return Err(format!(
            "{CRATE}'s tests catch {score:.1}% of its mutants, under {FLOOR}%: each missed one above is a line the \
             tests run without checking what it does"
        )
        .into());
    }
    Ok(())
}

/// The sum of what each folder's `outcomes.json` says.
fn read(dirs: &[PathBuf]) -> Result<Outcomes> {
    let mut all = Outcomes::default();
    for dir in dirs {
        let file = [dir.join("mutants.out/outcomes.json"), dir.join("outcomes.json")]
            .into_iter()
            .find(|path| path.is_file())
            .ok_or_else(|| format!("{} holds no outcomes.json", dir.display()))?;
        let json: Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
        all.add(outcomes(&json).map_err(|e| format!("{}: {e}", file.display()))?);
    }
    Ok(all)
}

/// Prints each missed mutant and the score, and gives the score.
fn say(all: &Outcomes) -> f64 {
    for missed in &all.missed {
        println!("missed: {missed}");
    }
    let score = all.score();
    println!(
        "mutants of {CRATE}: {} caught, {} timed out, {} missed, {} did not build: {score:.1}% caught (floor {FLOOR}%)",
        all.caught,
        all.timeouts,
        all.missed.len(),
        all.unviable
    );
    score
}

/// What one `outcomes.json` says, or why it cannot be judged: a part that was stopped, a baseline that failed, or
/// no list at all.
pub(crate) fn outcomes(json: &Value) -> std::result::Result<Outcomes, String> {
    let list = json.get("outcomes").and_then(Value::as_array).ok_or("it lists no outcomes")?;
    // cargo-mutants writes the file anew after each mutant, and this only once it is through them all.
    if json.get("end_time").and_then(Value::as_str).is_none() {
        return Err(format!("this part was stopped before its end, with {} outcomes written", list.len()));
    }
    let mut found = Outcomes::default();
    for outcome in list {
        // ast-grep-ignore: json-as-unwrap-or — cargo-mutants outcomes.json may omit summary on odd rows
        let summary = outcome.get("summary").and_then(Value::as_str).unwrap_or_default();
        let Some(mutant) = outcome.pointer("/scenario/Mutant") else {
            // The baseline: the tests as they are, which must pass before any mutant means anything.
            if summary != "Success" {
                return Err(format!("the unmutated tests did not pass ({summary})"));
            }
            continue;
        };
        // ast-grep-ignore: json-as-unwrap-or — cargo-mutants may omit a mutant name; label the row anyway
        let name = mutant.get("name").and_then(Value::as_str).unwrap_or("a mutant with no name");
        match summary {
            "CaughtMutant" => found.caught += 1,
            "MissedMutant" => found.missed.push(name.to_owned()),
            "Timeout" => found.timeouts += 1,
            "Unviable" => found.unviable += 1,
            other => return Err(format!("{name}: an outcome this does not know, {other}")),
        }
    }
    Ok(found)
}

#[cfg(test)]
#[path = "mutants_tests.rs"]
mod tests;
