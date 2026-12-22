//! Weft's gate runner. Every gate CI runs is a subcommand here, so a green `cargo xtask gates` on a
//! laptop means a green CI run.

mod affected;
mod app_sdk;
mod architecture;
mod astro_css;
mod background;
mod build_time;
mod changelog;
mod containers;
mod coverage;
mod css;
mod css_layers;
mod cursor_paths;
mod dashboard;
mod deploy_scripts;
mod fuzz;
mod gates;
mod hygiene_root;
mod images;
mod map;
mod mcp_hop;
mod metadata;
mod migrations;
mod mutants;
mod orphan_kills;
mod postgres;
mod posthog;
mod public_leaks;
mod rule_pack;
mod rust_tests;
mod scan;
mod security;
mod semgrep;
mod site;
mod site_buttons;
mod site_cli;
mod site_prose;
mod specs;
mod team_sql;
mod tlc;
mod tool_hosts;
mod tools_lib;
mod tools_proxy;
mod tools_schema;
mod upgrade_wiring;
mod web_graph;
mod web_lint;
mod web_rules;
mod workflows;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
cargo xtask <command>

  gates        every gate on every crate (skips tools this machine lacks, and says so)
  affected     the gates on what changed since --base (default origin/main): the quick loop
  ci           what CI runs: `affected` against --base, or everything without one; missing tools fail
               `--leg rust|site|dashboard` runs one CI leg (decision 0208); default all
  check        the static checks only, no compiling: architecture, file sizes, crate map, secrets, the Rust rule pack
  pre-commit   formatting, the static checks, clippy, and the web lint when a web file is staged: what the git hook runs
  map          print the crate map; `map --write` rewrites it in CLAUDE.md
  specs        model-check every TLA+ spec in specs/tla (needs Java)
  coverage     each gated crate's own tests measured and held to its layer's floor; name crates to measure only them
  mutants      the domain's mutation score, held to 70% (hours: `--shard k/n` runs a part, `--judge dir...` judges parts)
  semgrep      Weft's Semgrep rules against their fixtures, then every file (needs .semgrep/requirements.txt's release)
  fuzz         every fuzz target under cargo-fuzz, five minutes each (`--time s`, or name targets; needs the pinned nightly)
  build-time   this tree and --base built clean, one after the other: more than a tenth slower needs a sign-off
  needs-node   prints whether `ci --base` would run a web gate (true or false): CI sets up Node only then
  needs-site   prints whether `ci --base` would run the marketing site gate
  needs-dashboard  prints whether `ci --base` would run the dashboard gate
  needs-criu   prints whether `ci --base` would run the container tests: CI installs CRIU only then
  needs-buildah  prints whether `ci --base` would run the image builder's tests: CI sees to buildah only then
  needs-semgrep  prints whether `ci --base` would run Semgrep: CI installs it only then
  gate-minutes   prints how many minutes a rust CI leg may take for `ci --base` (browser legs have their own)
";

pub(crate) type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let outcome = match args.first().map(String::as_str) {
        Some("gates") => gates::all(&root, gates::Mode::Local),
        Some("affected") => match leg_flag(&args) {
            Ok(leg) => {
                let base = flag(&args, "--base").unwrap_or("origin/main");
                gates::affected(&root, gates::Mode::Local, Some(base), leg)
            }
            Err(error) => Err(error),
        },
        Some("ci") => match leg_flag(&args) {
            Ok(leg) => {
                gates::affected(&root, gates::Mode::Ci, flag(&args, "--base").filter(|b| !b.is_empty()), leg)
            }
            Err(error) => Err(error),
        },
        Some("check") => {
            gates::static_checks(&root).and_then(|()| rule_pack::check(&root, gates::Mode::Local))
        }
        Some("pre-commit") => gates::pre_commit(&root),
        Some("map") => map::run(&root, args.get(1).is_some_and(|flag| flag == "--write")),
        Some("specs") => gates::specs(&root, gates::Mode::Ci),
        Some("coverage") => coverage::standalone(&root, args.get(1..).unwrap_or_default()),
        Some("mutants") => mutants::run(&root, args.get(1..).unwrap_or_default()),
        Some("fuzz") => fuzz::run(&root, args.get(1..).unwrap_or_default()),
        Some("build-time") => build_time::run(&root, args.get(1..).unwrap_or_default()),
        Some("semgrep") => semgrep::standalone(&root),
        Some("needs-node") => affected::needs_node(&root, flag(&args, "--base").filter(|b| !b.is_empty()))
            .map(|yes| println!("{yes}")),
        Some("needs-site") => affected::needs_site(&root, flag(&args, "--base").filter(|b| !b.is_empty()))
            .map(|yes| println!("{yes}")),
        Some("needs-dashboard") => {
            affected::needs_dashboard(&root, flag(&args, "--base").filter(|b| !b.is_empty()))
                .map(|yes| println!("{yes}"))
        }
        Some("needs-criu") => affected::needs_criu(&root, flag(&args, "--base").filter(|b| !b.is_empty()))
            .map(|yes| println!("{yes}")),
        Some("needs-buildah") => {
            affected::needs_buildah(&root, flag(&args, "--base").filter(|b| !b.is_empty()))
                .map(|yes| println!("{yes}"))
        }
        Some("gate-minutes") => {
            affected::gate_minutes(&root, flag(&args, "--base").filter(|b| !b.is_empty()))
                .map(|minutes| println!("{minutes}"))
        }
        Some("needs-semgrep") => {
            affected::needs_semgrep(&root, flag(&args, "--base").filter(|b| !b.is_empty()))
                .map(|yes| println!("{yes}"))
        }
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

/// The value after `name` on the command line.
fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|arg| arg == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn leg_flag(args: &[String]) -> Result<gates::Leg> {
    match flag(args, "--leg") {
        Some(name) => gates::Leg::parse(name),
        None => Ok(gates::Leg::All),
    }
}

fn workspace_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().map_or_else(|| manifest_dir.to_path_buf(), Path::to_path_buf)
}
