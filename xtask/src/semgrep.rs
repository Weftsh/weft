//! Semgrep with Weft's own rules (`.semgrep/`, decision 0119): what clippy cannot see, such as a secret a derived
//! `Debug` would print, a blocking call on an async worker, TLS verification turned off, a shell script or SQL built
//! from values, or a workflow that runs what a pull request wrote. It reads the files a change touches, offline:
//! no registry, no account, no metrics.

use std::path::Path;

use crate::Result;
use crate::background::Background;
use crate::gates::{self, Mode};

/// Every package CI installs Semgrep with, each at an exact version: the release the rules are written for.
const REQUIREMENTS: &str = ".semgrep/requirements.txt";
/// Where CI installs Semgrep, under its home: the folder its cache saves and restores.
const VENV: &str = ".cache/weft-semgrep";
/// What decides what Semgrep finds in a file it already read: a change to one reads every file again.
const INPUTS: [&str; 2] = [".semgrep/", ".semgrepignore"];
/// The code Semgrep reads: Rust, the web packages', and the steps GitHub runs (below).
const CODE: [&str; 6] = [".rs", ".ts", ".tsx", ".js", ".mjs", ".astro"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lint {
    /// The rules against their fixtures, then every file.
    Everything,
    /// Only these files, of those `.semgrepignore` leaves in (possibly none).
    Files(Vec<String>),
}

impl Lint {
    /// What a change to `changed` needs read.
    pub(crate) fn of(changed: &[String]) -> Self {
        if changed.iter().any(|file| INPUTS.iter().any(|input| file.starts_with(input))) {
            return Self::Everything;
        }
        Self::Files(changed.iter().filter(|file| read(file)).cloned().collect())
    }

    pub(crate) fn runs(&self) -> bool {
        !matches!(self, Self::Files(files) if files.is_empty())
    }
}

fn read(file: &str) -> bool {
    CODE.iter().any(|ext| file.ends_with(ext)) || crate::workflows::holds_steps(file)
}

/// What runs Semgrep, given the virtualenv to install it in (CI) or nothing (it is on `PATH`), whether to test the rules
/// first, and the `--include`s to read. Values reach it as arguments, never in the script's text.
const SCRIPT: &str = r#"set -e
venv=$1 everything=$2
shift 2
if [ -n "$venv" ]; then
  [ -x "$venv/bin/semgrep" ] ||
    { python3 -m venv "$venv" && "$venv/bin/pip" install -q --disable-pip-version-check -r .semgrep/requirements.txt; }
  PATH=$venv/bin:$PATH
fi
if [ "$everything" = yes ]; then
  (cd .semgrep && semgrep --test --metrics=off --disable-version-check .)
fi
exec semgrep scan --config .semgrep --error --metrics=off --disable-version-check --quiet "$@" .
"#;

/// Starts Semgrep on what `lint` names, beside the gates that follow it: `None` when there is nothing left for it to
/// read or, on a developer's machine, it is not installed. In CI it first installs itself, at the release the rules
/// pin, in the virtualenv CI caches: beside clippy and the tests, that costs a run no time (decision 0119).
pub(crate) fn start(root: &Path, mode: Mode, lint: &Lint) -> Result<Option<Background>> {
    let includes: Vec<String> = match lint {
        Lint::Everything => Vec::new(),
        // Named as `--include`s of a scan of the whole tree, not as targets: Semgrep reads a target it is named
        // even when `.semgrepignore` leaves it out. A file the change removed is not there to name.
        Lint::Files(files) => {
            let left: Vec<String> = files
                .iter()
                .filter(|file| root.join(file).is_file())
                .map(|file| format!("--include=/{file}"))
                .collect();
            if left.is_empty() {
                gates::skip("every file Semgrep would read was removed")?;
                return Ok(None);
            }
            left
        }
    };
    let venv = match mode {
        Mode::Ci => {
            let home = std::env::var("HOME").map_err(|_| "HOME is not set: CI keeps Semgrep under it")?;
            format!("{home}/{VENV}")
        }
        Mode::Local => {
            let home = std::env::var("HOME").unwrap_or_default();
            let Some(Found { release, venv }) = found("semgrep", &home) else {
                gates::missing("semgrep", mode)?;
                return Ok(None);
            };
            let pinned = pinned(root)?;
            if release != pinned {
                eprintln!(
                    "  NOTE: semgrep {release} is installed and the rules are written for {pinned} ({REQUIREMENTS}): \
                     what it finds may differ from CI"
                );
            }
            venv
        }
    };
    let everything = if *lint == Lint::Everything { "yes" } else { "no" };
    let mut args = vec!["-c", SCRIPT, "semgrep", venv.as_str(), everything];
    args.extend(includes.iter().map(String::as_str));
    Background::start(root, "Semgrep", "sh", &args, &[]).map(Some)
}

/// Waits for Semgrep: what it found, if anything, fails the gate.
pub(crate) fn finish(semgrep: Option<Background>) -> Result {
    match semgrep {
        Some(semgrep) => {
            let took = semgrep.finish(false)?;
            println!("  {:.1}s since it started", took.as_secs_f64());
            Ok(())
        }
        None => Ok(()),
    }
}

/// `cargo xtask semgrep`: the rules against their fixtures, then every file, here and now.
pub(crate) fn standalone(root: &Path) -> Result {
    finish(start(root, Mode::Local, &Lint::Everything)?)
}

/// Semgrep as a developer's machine has it: its release, and the virtualenv to put first on `PATH` (none for one
/// already on it).
#[derive(Debug, PartialEq, Eq)]
struct Found {
    release: String,
    venv: String,
}

/// `program` (Semgrep on `PATH`), or else Semgrep in the virtualenv under `home` that CLAUDE.md has a developer
/// install it in, as CI does: a shell that never put that folder on `PATH` once skipped the gate, and CI was the
/// first to run it.
fn found(program: &str, home: &str) -> Option<Found> {
    if let Some(release) = release(program) {
        return Some(Found { release, venv: String::new() });
    }
    if home.is_empty() {
        return None;
    }
    let venv = format!("{home}/{VENV}");
    release(&format!("{venv}/bin/semgrep")).map(|release| Found { release, venv })
}

/// The release `program` says it is, if it runs.
fn release(program: &str) -> Option<String> {
    let output =
        std::process::Command::new(program).args(["--version", "--disable-version-check"]).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// The release `.semgrep/requirements.txt` pins.
fn pinned(root: &Path) -> Result<String> {
    let requirements = std::fs::read_to_string(root.join(REQUIREMENTS))?;
    requirements
        .lines()
        .find_map(|line| line.trim().strip_prefix("semgrep=="))
        .map(str::to_owned)
        .ok_or_else(|| format!("{REQUIREMENTS} pins no release of semgrep").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn reads_the_code_a_change_touches_and_nothing_else() {
        let changed = files(&[
            "bins/router/src/main.rs",
            "web/dashboard/src/app/page.tsx",
            "web/site/src/layouts/Base.astro",
            ".github/workflows/heavy.yml",
            ".github/actions/walk/action.yml",
            ".github/deploy/install.sh",
            "docs/decisions/0119-semgrep.md",
            "specs/tla/Lifecycle.tla",
            "Cargo.toml",
        ]);
        assert_eq!(
            Lint::of(&changed),
            Lint::Files(files(&[
                "bins/router/src/main.rs",
                "web/dashboard/src/app/page.tsx",
                "web/site/src/layouts/Base.astro",
                ".github/workflows/heavy.yml",
                ".github/actions/walk/action.yml",
            ]))
        );
    }

    #[test]
    fn reads_everything_again_when_the_rules_or_what_they_ignore_change() {
        assert_eq!(Lint::of(&files(&[".semgrep/requirements.txt"])), Lint::Everything);
        assert_eq!(Lint::of(&files(&[".semgrep/tls-verification-off.yml"])), Lint::Everything);
        assert_eq!(Lint::of(&files(&[".semgrepignore", "README.md"])), Lint::Everything);
    }

    #[test]
    fn runs_only_when_there_is_something_to_read() {
        assert!(!Lint::of(&files(&["docs/e2e.md", "specs/features/jobs.feature"])).runs());
        assert!(Lint::of(&files(&["xtask/src/semgrep.rs"])).runs());
        assert!(Lint::Everything.runs());
    }

    #[test]
    fn knows_the_release_the_rules_are_written_for() -> Result {
        let root = std::env::temp_dir().join(format!("weft-xtask-semgrep-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".semgrep"))?;
        std::fs::write(root.join(REQUIREMENTS), "rich==15.0.0\nsemgrep==1.188.0\nwcmatch==8.5.2\n")?;
        let found = pinned(&root);
        std::fs::remove_dir_all(&root)?;
        assert_eq!(found?, "1.188.0");
        Ok(())
    }

    #[test]
    fn finds_semgrep_in_its_virtualenv_when_it_is_not_on_the_path() -> Result {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let home = std::env::temp_dir().join(format!("weft-xtask-semgrep-home-{}", std::process::id()));
        let bin = home.join(VENV).join("bin");
        std::fs::create_dir_all(&bin)?;
        let mut program =
            std::fs::OpenOptions::new().write(true).create_new(true).mode(0o755).open(bin.join("semgrep"))?;
        program.write_all(b"#!/bin/sh\necho 1.188.0\n")?;
        drop(program);
        let home = home.display().to_string();
        let in_venv = found("a-program-no-path-holds", &home);
        let nowhere = found("a-program-no-path-holds", "/a/home/with/no/virtualenv");
        std::fs::remove_dir_all(&home)?;
        assert_eq!(in_venv, Some(Found { release: "1.188.0".to_owned(), venv: format!("{home}/{VENV}") }));
        assert_eq!(nowhere, None);
        Ok(())
    }
}
