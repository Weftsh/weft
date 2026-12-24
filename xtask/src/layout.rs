//! Holds every Rust file to rustfmt's layout. `cargo fmt` goes from module to module, so it never sees a file that no
//! `mod` in the source names: those of `security/`, which `build.rs` includes, and the fuzz targets, a package of their
//! own. Here rustfmt is handed the files themselves, shared out among the processors.

use std::path::Path;
use std::process::Command;

use crate::Result;

/// What Semgrep's rules are tried on: some hold code as nobody would lay it out, which is what the rule has to see.
const FIXTURES: &str = ".semgrep/";

/// Every Rust file of the tree, those git does not track yet too.
pub(crate) fn check(root: &Path) -> Result {
    let files = crate::scan::repo_files(root)?;
    match problem(root, &files) {
        Some(problem) => Err(problem.into()),
        None => Ok(()),
    }
}

/// What is wrong with the layout of the Rust files among `files`, and the command that repairs it.
pub(crate) fn problem(root: &Path, files: &[String]) -> Option<String> {
    let rust: Vec<&String> = files
        .iter()
        .filter(|file| file.ends_with(".rs") && !file.starts_with(FIXTURES) && root.join(file).is_file())
        .collect();
    let processors = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let share = rust.len().div_ceil(processors).max(1);
    let answers: Vec<_> = std::thread::scope(|threads| {
        let started: Vec<_> =
            rust.chunks(share).map(|files| threads.spawn(|| laid_out_otherwise(root, files))).collect();
        started
            .into_iter()
            .map(|share| share.join().unwrap_or_else(|_| Err("stopped short".into())))
            .collect()
    });
    let mut otherwise = Vec::new();
    for answer in answers {
        match answer {
            Ok(files) => otherwise.extend(files),
            Err(why) => return Some(format!("rustfmt could not read every file: {why}")),
        }
    }
    // A file is also read as the module of another, so two shares may both name it.
    otherwise.sort();
    otherwise.dedup();
    let files = otherwise.join(" ");
    (!otherwise.is_empty()).then(|| {
        format!(
            "{} Rust file(s) not laid out as rustfmt does. Repair: `rustfmt {files}` (`cargo fmt` does not see every file)",
            otherwise.len()
        )
    })
}

/// Which of `files`, and of the modules they name, rustfmt would lay out otherwise.
fn laid_out_otherwise(root: &Path, files: &[&String]) -> std::result::Result<Vec<String>, String> {
    let answer = Command::new("rustfmt")
        .args(["--check", "-l", "--"])
        .args(files)
        .current_dir(root)
        .output()
        .map_err(|error| format!("{error} (`rustup component add rustfmt`)"))?;
    let whole = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let named: Vec<String> = String::from_utf8_lossy(&answer.stdout)
        .lines()
        .map(|file| {
            Path::new(file).strip_prefix(&whole).map_or(file.into(), |file| file.display().to_string())
        })
        .collect();
    // It fails with nothing named when it could not parse a file, and says of that alone why.
    if answer.status.success() || !named.is_empty() {
        Ok(named)
    } else {
        Err(String::from_utf8_lossy(&answer.stderr).trim().to_owned())
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
