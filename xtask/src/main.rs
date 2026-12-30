//! Weft's gate runner. Every gate CI runs is a subcommand here, so a green `cargo xtask gates` on a
//! laptop means a green CI run.

mod affected;
mod agent_reading;
mod app_sdk;
mod architecture;
#[cfg(test)]
mod asks_bash;
mod astro_css;
mod background;
#[cfg(test)]
mod branch_rules_tests;
mod build_time;
mod changelog;
#[cfg(test)]
mod check_specs_tests;
mod containers;
mod coverage;
mod css;
mod css_layers;
mod cursor_paths;
mod dashboard;
mod date_millis;
mod deploy_scripts;
mod doc_links;
mod e2e_env;
mod e2e_fences;
mod e2e_hosts;
#[cfg(test)]
mod factory_check_history_tests;
#[cfg(test)]
mod factory_check_paths_tests;
#[cfg(test)]
mod factory_check_tests;
mod factory_scripts;
mod font_letters;
mod fuzz;
mod gates;
mod guide_settings;
mod hard_cases;
mod hygiene_root;
mod images;
mod layout;
mod leave_behind;
mod legs;
mod let_go_ports;
mod licence_words;
mod map;
mod mcp_hop;
mod metadata;
mod migrations;
mod mutants;
mod only_tests_build;
mod orphan_kills;
mod other_tree;
mod own_files_by_name;
mod own_subscriber;
#[cfg(test)]
mod own_tree;
mod own_tree_ways;
mod parted;
mod postgres;
mod posthog;
mod privacy_page;
mod public_leaks;
mod readme_status;
mod rule_pack;
mod rust_test_run;
mod scan;
mod scenario_steps;
mod scenarios;
mod secret_shapes;
mod security;
mod semgrep;
mod shake;
mod shake_loops;
mod shell_commands;
mod shipped_test_names;
mod site;
mod site_buttons;
mod site_cli;
mod site_copy;
mod site_prose;
mod specs;
mod started_by_path;
mod team_sql;
mod temp_folder;
mod temp_folders;
mod test_files;
mod test_programs;
mod timed_steps;
mod timed_waits;
mod tlc;
mod tool_hosts;
mod tools_lib;
mod tools_proxy;
mod tools_python;
mod tools_schema;
mod unnamed_files;
mod upgrade_wiring;
mod walk_areas;
mod walk_changed;
mod web_graph;
mod web_lint;
mod web_rules;
mod web_suites;
mod workflows;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const HELP: &str = "\
cargo xtask <command>

  gates        every gate on every crate (skips tools this machine lacks, and says so)
  affected     the gates on what changed since --base (default origin/main): the quick loop
  ci           what CI runs: `affected` against --base, or everything without one; missing tools fail
               `--leg lint|rust|containers|coverage|site|dashboard` runs one CI leg (decisions 0208, 0215), and
               `--part k/n` a part of the rust or the dashboard one; default all
  check        the static checks only, no compiling: the layout of Rust files, architecture, file sizes, crate map,
               secrets, the Rust rule pack
  pushed       <commit>: refuses what the push of it brings to origin/main without its changelog note (decision 0110)
               and what tries it (decision 0237), with exit code 3; what .githooks/pre-push asks, and `check` of HEAD
  pre-commit   formatting, the static checks, clippy, and the web lint when a web file is staged: what the git hook runs
  map          print the crate map in full; `map --write` rewrites the short one in CLAUDE.md
  scenarios    each scenario of specs/features that the change since --base (default origin/main) adds or edits, as
               `file:line name`, and some that use a step it changes; what is left out is said on stderr
  walk-areas   the areas of the walk that the change since --base (default origin/main) reaches, one a line, and on
               stderr what each is walked for: what `tools/walk.sh changed` asks
  walk-new     <from> <to>: what was merged between the two and gives users something, what is left to try by hand
               first: what `tools/walk.sh new` prints
  specs        model-check every TLA+ spec in specs/tla (needs Java)
  coverage     each gated crate's own tests measured and held to its layer's floor; name crates to measure only them
  mutants      the domain's mutation score, held to 70% (hours: `--plan` says into how many
               parts they go, `--shard k/n` runs one, `--judge dir...` judges them all)
  semgrep      Weft's Semgrep rules against their fixtures, then every file (needs .semgrep/requirements.txt's release)
  shake        the Rust tests and the tests of scripts under tools/ that the change since --base (default origin/main)
               adds or edits, and the scenarios of weft-features that `scenarios` names for it, or the one `--test
               <name>`, or each `--scenario <file>:<line>`, ten runs each beside loops that want every processor:
               which of them fail on a busy machine; `--dashboard` for the scenarios that need a browser (pnpm and a Chrome), and `--script <file>`
               for one test of a script under tools/
  fuzz         every fuzz target under cargo-fuzz, five minutes each (`--time s`, or name targets; needs the pinned nightly)
  leave-behind takes every file with what looks like a credential out of the folder a failed CI job leaves as an
               artifact, and says which
  build-time   this tree and --base built clean, one after the other: more than a tenth slower needs a sign-off
  plan         which legs `ci --base` would run, in how many parts, and what they install, `name=value` a line: the
               outputs of CI's plan job; `--event pull_request` also asks for its changelog note (decision 0110)
               and what tries it (decision 0237)
";

pub(crate) type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let built_in = [env!("CARGO_MANIFEST_DIR"), env!("WEFT_XTASK_CHECKS_OF")].map(Path::new);
    if let Err(error) =
        other_tree::run_in().and_then(|run_in| other_tree::refuse(&built_in, run_in.as_deref()))
    {
        eprintln!("xtask: {error}");
        return ExitCode::FAILURE;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let outcome = match args.first().map(String::as_str) {
        Some("gates") => gates::all(&root, gates::Mode::Local),
        Some("affected") => leg_flag(&args).and_then(|(leg, part)| {
            let base = flag(&args, "--base").unwrap_or("origin/main");
            gates::affected(&root, gates::Mode::Local, Some(base), leg, part)
        }),
        Some("ci") => leg_flag(&args).and_then(|(leg, part)| {
            let base = flag(&args, "--base").filter(|base| !base.is_empty());
            gates::affected(&root, gates::Mode::Ci, base, leg, part)
        }),
        Some("check") => gates::check(&root),
        Some("pushed") => changelog::ask(&root, args.get(1).map_or("HEAD", String::as_str), &|line| {
            eprintln!("{line}");
        }),
        Some("pre-commit") => gates::pre_commit(&root),
        Some("map") => map::run(&root, args.get(1).is_some_and(|flag| flag == "--write")),
        Some("scenarios") => scenarios::run(&root, flag(&args, "--base").unwrap_or("origin/main")),
        Some("walk-areas") => walk_changed::run(&root, flag(&args, "--base").unwrap_or("origin/main")),
        Some("walk-new") => {
            changelog::list(&root, args.get(1).map(String::as_str), args.get(2).map(String::as_str))
        }
        Some("specs") => gates::specs(&root, gates::Mode::Ci),
        Some("coverage") => coverage::standalone(&root, args.get(1..).unwrap_or_default()),
        Some("mutants") => mutants::run(&root, args.get(1..).unwrap_or_default()),
        Some("shake") => shake::run(&root, args.get(1..).unwrap_or_default()),
        Some(shake_loops::COMMAND) => shake_loops::turn(args.get(1).map(String::as_str)),
        Some("fuzz") => fuzz::run(&root, args.get(1..).unwrap_or_default()),
        Some("build-time") => build_time::run(&root, args.get(1..).unwrap_or_default()),
        Some("leave-behind") => leave_behind::clean(&root, args.get(1).map(String::as_str)),
        Some("semgrep") => semgrep::standalone(&root),
        Some("plan") => plan(&root, flag(&args, "--base").filter(|b| !b.is_empty()), flag(&args, "--event")),
        _ => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\nxtask: {error}");
            if error.is::<changelog::Refused>() {
                ExitCode::from(changelog::REFUSED)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

/// The value after `name` on the command line.
fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|arg| arg == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn leg_flag(args: &[String]) -> Result<(legs::Leg, legs::Part)> {
    let leg = flag(args, "--leg").map_or(Ok(legs::Leg::All), legs::Leg::parse)?;
    let part = flag(args, "--part").map_or(Ok(legs::Part::WHOLE), legs::Part::parse)?;
    Ok((leg, part))
}

fn plan(root: &Path, base: Option<&str>, event: Option<&str>) -> Result {
    // Every run of CI starts with its plan, and no leg starts without it: what is asked of a change as a whole is here.
    if let Some(change) = changelog::Change::of_event(event) {
        changelog::hold(root, change)?;
    }
    let shaken = shake::wanted(root, event)?;
    for (name, value) in legs::outputs(root, &affected::plan_since(root, base)?, shaken)? {
        println!("{name}={value}");
    }
    Ok(())
}

fn workspace_root() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir.parent().map_or_else(|| manifest_dir.to_path_buf(), Path::to_path_buf)
}
