//! Weft's Rust rule pack (`.unslop/`, decision 0130): clippy's settings, and ast-grep's rules over the syntax tree for
//! what a lint over one expression cannot see, such as a value named as a secret in a log line, or a lock taken in an
//! `if let`'s condition and again in its block. Each rule is tested against its cases, then every Rust, TypeScript,
//! JavaScript and Python file is read, with the rules of its own language: seconds for the whole tree, so it runs with
//! the static checks, before each commit and in every run.

use std::path::Path;
use std::process::Command;

use crate::Result;
use crate::gates::{self, Mode};

/// The one package CI installs ast-grep with, at the release the rules are written for.
const REQUIREMENTS: &str = ".unslop/requirements.txt";
/// Where CI installs it, under its home: the folder its cache saves and restores.
const VENV: &str = ".cache/weft-ast-grep";
/// ast-grep's project: where its rules and their cases are.
const CONFIG: &str = ".unslop/sgconfig.yml";
/// Its rules, one file each, and each rule's cases, `<rule>-test.yml`, as `sgconfig.yml` names them.
const RULES: &str = ".unslop/ast-grep/rules";
const CASES: &str = ".unslop/ast-grep/tests";

/// Tests the rules against their cases, then reads every file in a language that has any: what a rule finds fails the gate.
pub(crate) fn check(root: &Path, mode: Mode) -> Result {
    let bare = untested(&stems(&root.join(RULES))?, &stems(&root.join(CASES))?);
    if !bare.is_empty() {
        return Err(format!(
            "every rule of the pack comes with its cases, and these have none in {CASES}: {}",
            bare.join(", ")
        )
        .into());
    }
    let Some(program) = program(root, mode)? else { return Ok(()) };
    quiet(root, &program, &["test", "--config", CONFIG, "--skip-snapshot-tests"]).map_err(|failed| {
        format!("a rule of the pack missed one of its cases, or found a case it should pass: {failed}")
    })?;
    let scanned = Command::new(&program)
        .args(["scan", "--config", CONFIG, "--error", "."])
        .current_dir(root)
        .status()?;
    if scanned.success() {
        return Ok(());
    }
    Err("a rule of the pack found the code above: change it, or put `// ast-grep-ignore: <rule>` (in Python \
         `# ast-grep-ignore: <rule>`) on the line before with why (decision 0130)"
        .into())
}

/// ast-grep to run: in CI the release the pack pins, installed in the virtualenv CI caches when it is not there yet;
/// on a developer's machine the one on `PATH`, or none (a gate CI runs).
fn program(root: &Path, mode: Mode) -> Result<Option<String>> {
    let pinned = pinned(root)?;
    match mode {
        Mode::Ci => {
            let home = std::env::var("HOME").map_err(|_| "HOME is not set: CI keeps ast-grep under it")?;
            let venv = format!("{home}/{VENV}");
            let program = format!("{venv}/bin/ast-grep");
            if version(&program).as_deref() != Some(pinned.as_str()) {
                gates::run(root, "python3", &["-m", "venv", "--clear", &venv])?;
                let pip = format!("{venv}/bin/pip");
                gates::run(
                    root,
                    &pip,
                    &["install", "-q", "--disable-pip-version-check", "-r", REQUIREMENTS],
                )?;
            }
            Ok(Some(program))
        }
        Mode::Local => {
            let Some(found) = version("ast-grep") else {
                gates::missing("ast-grep (`pip install -r .unslop/requirements.txt` in a virtualenv)", mode)?;
                return Ok(None);
            };
            if found != pinned {
                eprintln!(
                    "  NOTE: ast-grep {found} is installed and the rules are written for {pinned} ({REQUIREMENTS}): \
                     what it finds may differ from CI"
                );
            }
            Ok(Some("ast-grep".to_owned()))
        }
    }
}

/// The release `.unslop/requirements.txt` pins.
fn pinned(root: &Path) -> Result<String> {
    let text = std::fs::read_to_string(root.join(REQUIREMENTS))?;
    text.lines()
        .find_map(|line| line.trim().strip_prefix("ast-grep-cli=="))
        .map(str::to_owned)
        .ok_or_else(|| format!("{REQUIREMENTS} pins no `ast-grep-cli==<release>`").into())
}

/// The release of the ast-grep `program` names, if it runs: `ast-grep --version` says `ast-grep 0.51.3`.
fn version(program: &str) -> Option<String> {
    let output =
        Command::new(program).arg("--version").output().ok().filter(|output| output.status.success())?;
    String::from_utf8_lossy(&output.stdout).split_whitespace().nth(1).map(str::to_owned)
}

/// Runs `program`, showing what it said only when it fails.
fn quiet(root: &Path, program: &str, args: &[&str]) -> Result {
    let output = Command::new(program).args(args).current_dir(root).output()?;
    if output.status.success() {
        return Ok(());
    }
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    Err(format!("`{program} {}` exited with {}", args.join(" "), output.status).into())
}

/// The rules, of `rules`, with no `<rule>-test` among `cases`.
fn untested(rules: &[String], cases: &[String]) -> Vec<String> {
    rules.iter().filter(|rule| !cases.contains(&format!("{rule}-test"))).cloned().collect()
}

/// The names of the YAML files in `dir`, without `.yml`, sorted.
fn stems(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".yml") {
            names.push(stem.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

#[cfg(test)]
#[path = "rule_pack_tests.rs"]
mod tests;
