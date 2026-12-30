//! The gates, in the order CI runs them. The first red gate stops the run: a failure costs no more minutes
//! than it has to. Each gate has the machine to itself (`tlc.rs` says why), but for Semgrep and the web lint, each a
//! few seconds of one processor, which run beside clippy and the tests. CI splits them across runners (`legs.rs`).

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use crate::affected::{self, Plan, Scope};
use crate::architecture::Architecture;
use crate::legs::{self, Leg, Part};
use crate::metadata::{self, cargo};
use crate::only_tests_build::TestFiles;
use crate::specs::Specs;
use crate::{
    Result, astro_css, changelog, layout, map, migrations, rule_pack, rust_test_run, scan, tlc, web_graph,
    web_lint, web_rules,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A developer's machine: a gate whose tool is missing is skipped, loudly.
    Local,
    /// CI: every gate runs, and a missing tool is a failure.
    Ci,
}

/// Every gate on everything.
pub(crate) fn all(root: &Path, mode: Mode) -> Result {
    legs::run(root, mode, &Plan::EVERYTHING, Leg::All, Part::WHOLE)
}

/// The gates on what changed since `base`. An unknown base, or a change to a global input, means everything.
pub(crate) fn affected(root: &Path, mode: Mode, base: Option<&str>, leg: Leg, part: Part) -> Result {
    let changed = match base {
        Some(base) => affected::changed_files(root, base)?,
        None => None,
    };
    let plan = match &changed {
        Some(files) => affected::plan_for(files, &metadata::workspace_packages(root)?),
        None => Plan::EVERYTHING,
    };
    legs::describe(changed.as_deref(), &plan, leg, part);
    // CI asks this once, in its plan job (`main.rs`): the legs have no history to answer from.
    if let (Mode::Local, Some(base)) = (mode, base) {
        changelog::hold(root, changelog::Change::Since(base))?;
    }
    // Migration edits are plan-wide: every CI leg checks them so a skipped browser leg cannot hide one.
    if let (Some(base), Some(_)) = (base, &changed) {
        let edits = migrations::edited(root, base)?;
        if !edits.is_empty() {
            return Err(edits.join("\n").into());
        }
    }
    legs::run(root, mode, &plan, leg, part)
}

pub(crate) fn pre_commit(root: &Path) -> Result {
    step("format", || layout::check(root))?;
    step("static checks", || static_checks(root))?;
    step("Rust rule pack", || rule_pack::check(root, Mode::Local))?;
    // ESLint, Prettier and Unslop's TypeScript packs when the commit holds a web file, beside clippy, which takes longer.
    let web_lint = if staged(root)?.iter().any(|file| file.starts_with("web/")) {
        step("web lint, started", || web_lint::start(root, Mode::Local))?
    } else {
        None
    };
    step("clippy", || clippy(root, &Scope::Everything))?;
    if web_lint.is_some() {
        step("web lint", || web_lint::finish(web_lint))?;
    }
    Ok(())
}

/// `cargo xtask check`: what can be said of the tree in seconds, without compiling it. The layout is looked at beside the
/// rest, so it adds little wait, and what either finds is said.
pub(crate) fn check(root: &Path) -> Result {
    let say = |line: &str| println!("{line}");
    let (laid_out, checked) = std::thread::scope(|threads| {
        let layout = threads
            .spawn(|| timed("layout", &say, || layout::check(root)).map_err(|error| error.to_string()));
        let checked = timed("static checks", &say, || static_checks(root));
        (layout.join().unwrap_or_else(|_| Err("the look at the layout stopped short".to_owned())), checked)
    });
    // Of the commits and not of the tree, for a clone whose hooks are off (`changelog_push.rs`).
    // ast-grep-ignore: switch-left-in-the-program (GitHub sets it on its runners, where CI's plan job asks instead)
    let on_github = std::env::var_os("GITHUB_ACTIONS").is_some();
    let note = timed("changelog note", &say, || changelog::here(root, on_github, &say));
    let wrong: Vec<String> = [
        checked.err().map(|error| error.to_string()),
        laid_out.err(),
        note.err().map(|error| error.to_string()),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !wrong.is_empty() {
        return Err(wrong.join(", and ").into());
    }
    timed("Rust rule pack", &say, || rule_pack::check(root, Mode::Local))
}

/// What `part` gives, once `say` got how long it took: also when it failed, as a slow one may.
fn timed<T>(name: &str, say: &dyn Fn(&str), part: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let done = part();
    say(&format!("{name} took {:.1} s", started.elapsed().as_secs_f64()));
    done
}

/// The files the commit being made holds.
fn staged(root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git").args(["diff", "--cached", "--name-only"]).current_dir(root).output()?;
    if !output.status.success() {
        return Err(format!("`git diff --cached` exited with {}", output.status).into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect())
}

pub(crate) fn static_checks(root: &Path) -> Result {
    let files = scan::repo_files(root)?;
    // Beside what is asked first, so that no check waits for it.
    let (tests, first) = std::thread::scope(|threads| {
        let first = threads.spawn(|| asked_first(root, &files).map_err(|error| error.to_string()));
        (TestFiles::of(root, &files), first.join())
    });
    let (tests, first) = (tests?, first.map_err(|_| "a static check stopped short: see above")?);
    let (packages, mut problems) = first?;
    problems.extend(side_by_side(&[
        &|| crate::secret_shapes::found(root, &files),
        &|| crate::secret_shapes::minted(root, &files),
        &|| crate::public_leaks::shape(root, &files, &tests),
        &|| crate::deploy_scripts::shape(root),
        &|| crate::orphan_kills::shape(root, &files),
        &|| crate::date_millis::shape(root, &files),
        &|| crate::security::shape(root, &files, &tests),
        &|| crate::unnamed_files::shape(root, &files, &tests),
        &|| crate::hard_cases::shape(root, &files),
        &|| crate::own_files_by_name::shape(root, &files),
        &|| crate::own_subscriber::shape(root, &files),
        &|| crate::own_tree_ways::shape(root, &files),
        &|| crate::test_programs::shape(root, &files, &tests),
        &|| crate::walk_areas::shape(root, &files),
        &|| crate::doc_links::shape(root, &files),
        &|| crate::guide_settings::shape(root, &files),
    ]));
    problems.extend(crate::shipped_test_names::shape(&files, &tests));
    problems.extend(web_rules::violations(root, &files));
    problems.extend(crate::css_layers::violations(root, &files));
    problems.extend(crate::font_letters::violations(root, &files));
    problems.extend(astro_css::violations(root, &files));
    problems.extend(web_graph::violations(root, &files));
    problems.extend(affected::web_reads::shape(root, &files));
    problems.extend(crate::workflows::shape(root));
    problems.extend(crate::workflows::trusts_a_forks_run(root, &files));
    problems.extend(crate::workflows::loses_githubs_answer(root, &files));
    problems.extend(crate::workflows::installs_into_the_system(root, &files));
    problems.extend(crate::workflows::laid_out_otherwise(root, &files));
    problems.extend(crate::upgrade_wiring::shape(root));
    problems.extend(crate::tools_proxy::shape(root));
    problems.extend(crate::tools_schema::shape(root));
    problems.extend(crate::tool_hosts::shape(root));
    problems.extend(crate::e2e_env::shape(root));
    problems.extend(crate::e2e_hosts::shape(root));
    problems.extend(crate::posthog::shape(root));
    problems.extend(crate::privacy_page::shape(root));
    problems.extend(crate::site_cli::shape(root));
    problems.extend(crate::site_prose::shape(root));
    problems.extend(crate::site_copy::shape(root, &files));
    problems.extend(crate::licence_words::shape(root, &files));
    problems.extend(crate::readme_status::shape(root));
    problems.extend(crate::agent_reading::shape(root, &files));
    problems.extend(crate::factory_scripts::shape(root, &files));
    problems.extend(crate::site_buttons::shape(root, &files));
    problems.extend(crate::cursor_paths::shape(root, &files));
    problems.extend(crate::let_go_ports::shape(root, &files, &tests));
    problems.extend(crate::mcp_hop::shape(root, &files));
    problems.extend(crate::hygiene_root::shape(root));
    problems.extend(crate::started_by_path::shape(root, &files));
    problems.extend(crate::team_sql::shape(root));
    problems.extend(crate::temp_folders::shape(root, &files, &tests));
    problems.extend(crate::timed_steps::shape(root, &files));
    problems.extend(crate::timed_waits::shape(root, &files));
    problems.extend(changelog::shape(root));
    problems.extend(migrations::shape(root));
    problems.extend(packages.iter().filter(|p| p.description.is_none()).map(|p| {
        format!("{} has no `description` in its Cargo.toml: say in one line what it is for", p.name)
    }));
    if let Err(stale) = map::check_fresh(root) {
        problems.push(stale.to_string());
    }
    if problems.is_empty() {
        return Ok(());
    }
    for problem in &problems {
        eprintln!("  - {problem}");
    }
    Err(format!("{} static check(s) failed", problems.len()).into())
}

/// The workspace's packages, and what the checks found that go by them or read every file's size.
fn asked_first(root: &Path, files: &[String]) -> Result<(Vec<metadata::Package>, Vec<String>)> {
    let packages = metadata::workspace_packages(root)?;
    let architecture = Architecture::load(root)?;
    let mut problems = architecture.violations(&packages);
    problems.extend(scan::forbidden_code(root, files, &architecture.forbidden_code(&packages)));
    problems.extend(scan::oversized_files(root, files));
    Ok((packages, problems))
}

/// What these checks found, in their order. The ones that take longest (a quarter of a second to one, where every other
/// takes a few hundredths) run at the same time, so that a check added beside them does not make the rest wait.
fn side_by_side(checks: &[&(dyn Fn() -> Vec<String> + Sync)]) -> Vec<String> {
    std::thread::scope(|threads| {
        let started: Vec<_> = checks.iter().map(|check| threads.spawn(check)).collect();
        started
            .into_iter()
            .flat_map(|check| {
                check.join().unwrap_or_else(|_| vec!["a static check stopped short: see above".to_owned()])
            })
            .collect()
    })
}

/// Every TLA+ model, as `cargo xtask specs` checks them.
pub(crate) fn specs(root: &Path, mode: Mode) -> Result {
    tlc::check(root, mode, &Specs::All, Part::WHOLE)
}

pub(crate) fn clippy(root: &Path, scope: &Scope) -> Result {
    let Some(selected) = rust_test_run::selection(scope) else { return skip("no crate changed") };
    let mut args = vec!["clippy", "--all-targets", "--locked"];
    args.extend(selected.iter().map(String::as_str));
    args.extend(["--", "-D", "warnings"]);
    run(root, &cargo(), &args)
}

pub(crate) fn skip(why: &str) -> Result {
    println!("  skipped: {why}");
    Ok(())
}

pub(crate) fn deny(root: &Path, mode: Mode) -> Result {
    if !has_tool(&cargo(), &["deny", "--version"]) {
        return missing("cargo-deny", mode);
    }
    run(
        root,
        &cargo(),
        // cargo-deny 0.22 takes `--config` before the subcommand.
        &["deny", "--config", ".unslop/deny.toml", "--log-level", "error", "check"],
    )
}

/// A crate that declares a dependency it never uses (decision 0126): read from the sources, in under a second.
pub(crate) fn machete(root: &Path, mode: Mode) -> Result {
    // cargo-machete takes itself for a cargo subcommand only where `CARGO_PKG_NAME` is unset, and `cargo xtask` (a
    // `cargo run`) sets it for everything xtask starts: with it, `machete` and every flag read as folders to search.
    let machete = |args: &[&str]| {
        let mut command = Command::new(cargo());
        command.arg("machete").args(args).env_remove("CARGO_PKG_NAME").current_dir(root);
        command
    };
    if !machete(&["--version"]).output().is_ok_and(|output| output.status.success()) {
        return missing("cargo-machete", mode);
    }
    if machete(&[]).status()?.success() {
        Ok(())
    } else {
        Err("a crate declares a dependency it never uses: remove it, or say why under \
             [package.metadata.cargo-machete] in its Cargo.toml (decision 0126)"
            .into())
    }
}

pub(crate) fn missing(tool: &str, mode: Mode) -> Result {
    match mode {
        Mode::Ci => Err(format!("{tool} is required in CI and is not installed").into()),
        Mode::Local => {
            eprintln!("  SKIPPED: {tool} is not installed here. CI will run this gate.");
            Ok(())
        }
    }
}

pub(crate) fn step<T>(name: &str, gate: impl FnOnce() -> Result<T>) -> Result<T> {
    println!("▶ {name}");
    let started = Instant::now();
    let done = gate().map_err(|error| format!("gate `{name}` failed: {error}"))?;
    println!("✓ {name} ({:.1}s)", started.elapsed().as_secs_f64());
    Ok(done)
}

pub(crate) fn run(root: &Path, program: &str, args: &[&str]) -> Result {
    run_with(root, program, args, &[])
}

pub(crate) fn run_with(root: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result {
    let status = command(root, program, args, env)?.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` exited with {status}", args.join(" ")).into())
    }
}

/// `program args` in `root`, with `env`, and without the variables by which git tells a hook, and all it starts, which
/// repository and index a commit is being made in: not even `env` can set those. Every test a gate runs starts here,
/// but for the script tests, which get less (`tools_lib`). The commit hook and `git rebase --exec` run gates, and git
/// heeds a variable before the folder it runs in: a test that made a repository of its own wrote to the one being
/// committed to. `git commit -a` then failed with "invalid object", and in a linked worktree the test's own commit
/// landed on the branch.
pub(crate) fn command(root: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<Command> {
    let mut command = Command::new(program);
    command.args(args).envs(env.iter().copied()).current_dir(root);
    let told = Command::new("git").args(["rev-parse", "--local-env-vars"]).output()?;
    if !told.status.success() {
        return Err(format!("`git rev-parse --local-env-vars` exited with {}", told.status).into());
    }
    for name in String::from_utf8_lossy(&told.stdout).lines() {
        command.env_remove(name);
    }
    Ok(command)
}

pub(crate) fn has_tool(program: &str, args: &[&str]) -> bool {
    Command::new(program).args(args).output().is_ok_and(|output| output.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `usage_test.py`, run by the commit hook, put its made-up files in the index of the commit, and in a linked worktree
    /// its commit on the branch. Rust's tests, run by `git rebase --exec`, did the same.
    #[test]
    fn a_test_that_makes_a_repository_leaves_the_one_being_committed_to_alone() {
        let root = std::env::temp_dir().join(format!("weft-xtask-commit-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&root));
        std::fs::create_dir_all(&root).unwrap();
        let script = "set -e\nhere=$(mktemp -d)\ntrap 'rm -rf \"$here\"' EXIT\ncd \"$here\"\ngit init -q\necho theirs > theirs\n\
                      git add .\ngit -c user.name=b -c user.email=b@example.com -c commit.gpgsign=false commit -qm theirs\n";
        std::fs::write(root.join("makes_a_repository_test.sh"), script).unwrap();
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"];
            let args = [&who[..], &["-c", "core.hooksPath=/dev/null"], args].concat();
            let done = command(&root, "git", &args, &[]).unwrap().output().unwrap();
            assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
            String::from_utf8_lossy(&done.stdout).into_owned()
        };
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "ours"]);
        let state = || (git(&["log", "--format=%s"]), git(&["ls-files"]), git(&["config", "core.bare"]));
        let before = state();
        let (dir, index) = (root.join(".git"), root.join(".git/index"));
        // As git sets them for the hook of a commit in a linked worktree.
        let told = [("GIT_DIR", dir.to_str().unwrap()), ("GIT_INDEX_FILE", index.to_str().unwrap())];
        run_with(&root, "bash", &["makes_a_repository_test.sh"], &told).unwrap();
        assert_eq!(state(), before);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Nothing in the log of a Mac's run said which part of the check took its five minutes (#1112).
    #[test]
    fn a_part_of_the_check_says_how_long_it_took_also_when_it_fails() {
        let said = std::cell::RefCell::new(Vec::new());
        let say = |line: &str| said.borrow_mut().push(line.to_owned());
        assert_eq!(timed("layout", &say, || 1), 1);
        assert_eq!(timed("static checks", &say, || Err::<(), _>("red")), Err("red"));
        let said = said.into_inner();
        assert_eq!(said.len(), 2, "{said:?}");
        for (line, name) in said.iter().zip(["layout", "static checks"]) {
            let took = line.strip_prefix(&format!("{name} took ")).and_then(|rest| rest.strip_suffix(" s"));
            assert!(took.is_some_and(|seconds| seconds.parse::<f64>().is_ok()), "{line}");
        }
    }

    /// Two merges of 21 December each left a check called twice, once from either side: a second for nothing, and every
    /// finding of it said twice.
    #[test]
    fn calls_each_static_check_once() {
        let text = include_str!("gates.rs");
        let from = text.find("fn static_checks").unwrap();
        let body = text[from..].split("\n}\n").next().unwrap();
        let calls: Vec<&str> = body
            .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
            .filter(|word| ["::shape", "::violations", "::found"].iter().any(|end| word.ends_with(end)))
            .map(|word| word.trim_start_matches("crate::"))
            .collect();
        assert!(calls.len() > 15 && calls.contains(&"security::shape"), "{calls:?}");
        for call in &calls {
            assert_eq!(calls.iter().filter(|other| *other == call).count(), 1, "{call} is called twice");
        }
    }
}
