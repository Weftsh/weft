//! Holds every Rust file to rustfmt's layout. `cargo fmt` goes from module to module, so it never sees a file that no
//! `mod` in the source names: those of `security/`, which `build.rs` includes, and the fuzz targets, a package of their
//! own. Here rustfmt is handed the files themselves, shared out among the processors: first those a crate starts with,
//! from which it goes to every module, then those it has not come by. Handed all at once, most were read three times.

use std::collections::HashSet;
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
    let (first, others): (Vec<&String>, Vec<&String>) =
        rust.into_iter().partition(|file| starts_a_crate(file));
    let mut otherwise = Vec::new();
    let mut read = HashSet::new();
    for asked in [first, others] {
        let left: Vec<&String> = asked.into_iter().filter(|file| !read.contains(*file)).collect();
        for answer in shared_out(root, &left) {
            match answer {
                Ok(looked) => {
                    otherwise.extend(looked.otherwise);
                    read.extend(looked.read);
                }
                Err(why) => return Some(format!("rustfmt could not read every file: {why}")),
            }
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

/// Whether cargo takes `file` for the start of a crate by its name, so that no other file has it as a module.
fn starts_a_crate(file: &str) -> bool {
    matches!(file.rsplit('/').next(), Some("lib.rs" | "main.rs" | "build.rs"))
}

/// What rustfmt says of `files`, a share for each processor.
fn shared_out(root: &Path, files: &[&String]) -> Vec<Answer> {
    let processors = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let share = files.len().div_ceil(processors).max(1);
    std::thread::scope(|threads| {
        let started: Vec<_> =
            files.chunks(share).map(|files| threads.spawn(|| looked(root, files))).collect();
        started
            .into_iter()
            .map(|share| share.join().unwrap_or_else(|_| Err("stopped short".into())))
            .collect()
    })
}

/// What rustfmt read, and what of it it would lay out otherwise.
#[derive(Debug, Default)]
struct Looked {
    read: Vec<String>,
    otherwise: Vec<String>,
}

type Answer = std::result::Result<Looked, String>;

/// Has rustfmt read `files` and the modules they name.
fn looked(root: &Path, files: &[&String]) -> Answer {
    // `--verbose` names each file as it is read, beside those `-l` lists.
    let answer = Command::new("rustfmt")
        .args(["--check", "-l", "--verbose", "--"])
        .args(files)
        .current_dir(root)
        .output()
        .map_err(|error| format!("{error} (`rustup component add rustfmt`)"))?;
    let whole = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let from_root = |file: &str| {
        Path::new(file).strip_prefix(&whole).map_or(file.into(), |file| file.display().to_string())
    };
    let mut looked = Looked::default();
    for line in String::from_utf8_lossy(&answer.stdout).lines() {
        if let Some(file) = line.strip_prefix("Formatting ") {
            looked.read.push(from_root(file));
        } else if !line.starts_with("Using rustfmt config file ") && !line.starts_with("Spent ") {
            looked.otherwise.push(from_root(line));
        }
    }
    // It fails with nothing named when it could not parse a file, and says of that alone why.
    if answer.status.success() || !looked.otherwise.is_empty() {
        Ok(looked)
    } else {
        Err(String::from_utf8_lossy(&answer.stderr).trim().to_owned())
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
