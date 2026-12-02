//! Weft's gate runner. Every gate CI runs is a subcommand here, so a green `cargo xtask gates` on a
//! laptop means a green CI run.

mod architecture;
mod gates;
mod map;
mod metadata;
mod scan;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
cargo xtask <command>

  gates        every gate, in the order CI runs them (skips tools this machine lacks, and says so)
  ci           the same, but a missing tool fails the run
  check        the static checks only, no compiling: architecture, file sizes, crate map, secrets
  pre-commit   formatting, the static checks and clippy: what the git hook runs
  map          print the crate map; `map --write` rewrites it in CLAUDE.md
  specs        model-check every TLA+ spec in specs/tla (needs Java)
";

pub(crate) type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let outcome = match args.first().map(String::as_str) {
        Some("gates") => gates::all(&root, gates::Mode::Local),
        Some("ci") => gates::all(&root, gates::Mode::Ci),
        Some("check") => gates::static_checks(&root),
        Some("pre-commit") => gates::pre_commit(&root),
        Some("map") => map::run(&root, args.get(1).is_some_and(|flag| flag == "--write")),
        Some("specs") => gates::specs(&root, gates::Mode::Ci),
        _ => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\nxtask: {error}");
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map_or_else(|| manifest_dir.to_path_buf(), Path::to_path_buf)
}
