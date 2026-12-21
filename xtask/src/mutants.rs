//! Mutation testing on the domain (decision 0114): cargo-mutants changes the domain's code one small way at a time
//! (a `>` made `>=`, a function's answer made a constant, a match arm taken out) and runs the domain's own tests
//! against each change. A change no test notices is a missed mutant: a line the tests run without checking what it
//! does. The score is the share of the changes that build which the tests catch, a timeout counting as caught; the
//! PRD holds it at 70% or more.
//!
//! About three thousand mutants, each a build and a test run, take hours: this runs by hand or in the on-demand
//! workflow (`.github/workflows/heavy.yml`), never on a push. `--shard k/n` runs one part of them, so several
//! machines share a run, and `--judge` reads the parts back and judges them together.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Result;
use crate::gates::{has_tool, run_with};

/// The least share of the domain's mutants its tests must catch (PRD, "Quality gates").
const FLOOR: f64 = 70.0;

/// The crate mutated: the one the PRD names.
const CRATE: &str = "weft-domain";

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

/// `cargo xtask mutants [--shard k/n] [--jobs n] [--out dir]`, or `cargo xtask mutants --judge dir...`.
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
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let out = value("--out").map_or_else(|| root.join("target/mutants"), PathBuf::from);
    let jobs = value("--jobs").cloned().unwrap_or_else(|| "2".to_owned());
    let out_arg = out.to_string_lossy().into_owned();
    let mut cargo = vec!["mutants", "-p", CRATE, "--test-tool", "nextest", "-j", &jobs, "--output", &out_arg];
    if let Some(shard) = value("--shard") {
        cargo.extend(["--shard", shard.as_str()]);
    }
    // cargo-mutants exits 2 when a mutant is missed and 3 when one times out: what counts is the score, judged
    // below from what it wrote. A baseline that fails (the tests failing unmutated) is said there too.
    if let Err(error) = run_with(root, "cargo", &cargo, &[]) {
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

/// What one `outcomes.json` says, or why it cannot be judged: a baseline that failed, or no mutants at all.
pub(crate) fn outcomes(json: &Value) -> std::result::Result<Outcomes, String> {
    let list = json.get("outcomes").and_then(Value::as_array).ok_or("it lists no outcomes")?;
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
