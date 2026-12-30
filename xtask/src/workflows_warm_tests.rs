//! warm.yml held to `specs/tla/WarmDependencies.tla` where no script of its own can be: one run at a time, none taken
//! from the queue, and in its turn a run builds only what main's manifests are by then (decision 2201), with the copy of
//! the workflow that main has (decision 2245). A run's further steps are `tools/lib/warm-publish_test.sh`'s.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::{Job, JobStep, jobs};
use crate::temp_folder::TempFolder;
use crate::test_programs::program;

const WARM: &str = include_str!("../../.github/workflows/warm.yml");
const NAME: &str = include_str!("../../tools/lib/warm-name.sh");

fn job(name: &str) -> Job {
    jobs(WARM).into_iter().find(|job| job.name == name).expect(name)
}

#[test]
fn a_run_asks_builds_and_puts_up_in_one_turn_and_none_that_waits_is_replaced() {
    let top = |key: &str| {
        let (_, block) = WARM.split_once(&format!("\n{key}:\n")).unwrap();
        block.lines().take_while(|line| line.starts_with(' ')).map(str::trim).collect::<Vec<_>>()
    };
    assert_eq!(top("on"), ["push:", "branches: [main]"]);
    // specs/tla/WarmDependenciesOrderMC.must-fail-replaces.cfg is the workflow without `queue: max`.
    assert_eq!(top("concurrency"), ["group: warm-dependencies", "queue: max", "cancel-in-progress: false"]);
    let order: Vec<_> = jobs(WARM).into_iter().map(|job| (job.name, job.needs)).collect();
    let needs = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        order,
        [
            ("ask".to_owned(), needs(&[])),
            ("build".to_owned(), needs(&["ask"])),
            ("publish".to_owned(), needs(&["ask", "build"])),
        ]
    );
}

/// A checkout with one manifest that says `state`, its own script that names it, and each file that `ask` compares.
fn checkout(tree: &Path, state: &str, script: &str) {
    for folder in [".cargo", "tools/lib", ".github/workflows"] {
        std::fs::create_dir_all(tree.join(folder)).unwrap();
    }
    for file in ["rust-toolchain.toml", ".cargo/config.toml", "Cargo.lock"] {
        std::fs::write(tree.join(file), "").unwrap();
    }
    for file in compared(&job("ask")) {
        std::fs::create_dir_all(tree.join(file).parent().unwrap()).unwrap();
        std::fs::write(tree.join(file), "").unwrap();
    }
    std::fs::write(tree.join("Cargo.toml"), state).unwrap();
    std::fs::write(tree.join(".github/workflows/warm.yml"), WARM).unwrap();
    let publish = "#!/bin/sh\n[ \"$1\" = there ] && [ -n \"$THERE\" ] && echo \"$THERE\"\n";
    for (file, text) in [("tools/lib/warm-name.sh", script), ("tools/lib/warm-publish.sh", publish)] {
        std::fs::write(tree.join(file), text).unwrap();
        std::fs::set_permissions(tree.join(file), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    for args in [&["init", "-q"][..], &["add", "."]] {
        assert!(program("git").args(args).current_dir(tree).status().unwrap().success());
    }
}

/// What `ask` says of building, for a run whose push had the manifest `own` when `main` has `now`, named by `script`.
fn builds(own: &str, now: &str, script: &str, there: &str) -> Option<String> {
    let dir = TempFolder::new("warm-ask");
    checkout(&dir, own, NAME);
    checkout(&dir.join("main-now"), now, script);
    ask(&dir, there).0
}

/// What the step `ask` says of building in the checkout `dir`, and its log.
fn ask(dir: &Path, there: &str) -> (Option<String>, String) {
    let step = job("ask").steps.into_iter().find_map(|step| step.run).unwrap();
    let out = program("bash")
        .args(["-eo", "pipefail", "-c", &step])
        .current_dir(dir)
        .env("THERE", there)
        .env("GITHUB_OUTPUT", dir.join("outputs"))
        .output()
        .unwrap();
    let said = std::fs::read_to_string(dir.join("outputs")).unwrap_or_default();
    assert_eq!(out.status.success(), !said.is_empty(), "{out:?}");
    let build = said.lines().find_map(|line| line.strip_prefix("build=")).map(str::to_owned);
    (build, String::from_utf8(out.stdout).unwrap())
}

#[test]
fn a_run_builds_only_for_the_manifests_main_has_in_its_turn() {
    assert_eq!(builds("one", "one", NAME, "false").as_deref(), Some("true"));
    assert_eq!(builds("one", "one", NAME, "true").as_deref(), Some("false"), "its file is there");
    // specs/tla/WarmDependenciesOrderMC.must-fail-any-state.cfg: it would push out the newest one's.
    assert_eq!(builds("one", "two", NAME, "false").as_deref(), Some("false"), "main moved on");
    let renamed = NAME.replace("echo \"deps-", "echo \"dependencies-");
    assert_ne!(renamed, NAME);
    assert_eq!(
        builds("one", "one", &renamed, "false").as_deref(),
        Some("false"),
        "main names it otherwise now"
    );
    assert_eq!(builds("one", "one", NAME, ""), None, "GitHub refused");
    // specs/tla/WarmDependenciesOrderMC.must-fail-any-copy.cfg: what fails would fail again in each run that waits, and
    // the run of the push that mended it stands behind them.
    let asks = job("ask");
    let files = compared(&asks);
    for file in [".github/workflows/warm.yml", "tools/lib/warm-publish.sh"] {
        assert!(files.contains(&file), "{files:?}");
    }
    for file in files {
        for mains in [Some("mended"), None] {
            let dir = TempFolder::new("warm-ask-copy");
            checkout(&dir, "one", NAME);
            checkout(&dir.join("main-now"), "one", NAME);
            let there = dir.join("main-now").join(file);
            match mains {
                Some(text) => std::fs::write(there, text).unwrap(),
                None => std::fs::remove_file(there).unwrap(),
            }
            let (build, log) = ask(&dir, "false");
            assert_eq!(build.as_deref(), Some("false"), "main's {file}: {mains:?}");
            assert!(log.contains(&format!("main's {file} is not this run's")), "{log}");
        }
    }
}

/// It looks at `main` before it asks for the file, and what it builds and attests is its own push's commit.
#[test]
fn only_the_question_reads_main_as_it_is_now() {
    let ask = job("ask");
    let of = |step: &JobStep, key: &str| step.with.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    let read: Vec<_> = ask.steps.iter().map(|step| (of(step, "ref"), of(step, "path"))).collect();
    assert_eq!(read, [(None, None), (Some("main".into()), Some("main-now".into())), (None, None)]);
    assert!(ask.body.contains("\n      build: ${{ steps.ask.outputs.build }}\n"), "{}", ask.body);
    let build = job("build");
    assert_eq!(build.if_condition.as_deref(), Some("needs.ask.outputs.build == 'true'"));
    for step in build.steps.iter().chain(&job("publish").steps) {
        assert_eq!(of(step, "ref"), None);
    }
}

/// The files `ask` compares with `main`'s: what its `for file in` goes through.
fn compared(ask: &Job) -> Vec<&str> {
    let lists =
        ask.body.lines().filter_map(|line| line.trim().strip_prefix("for file in ")?.strip_suffix("; do"));
    let [list] = lists.collect::<Vec<_>>()[..] else { panic!("one list in `ask`: {}", ask.body) };
    list.split_whitespace().collect()
}

/// The paths under `tools/` that a job of the workflow `text` names outside its comments, however it leads to them, and
/// `ask` does not compare. `warm-name.sh` needs no place there: `ask` compares the names it gives.
fn not_compared(text: &str) -> Vec<String> {
    let jobs = jobs(text);
    let compared = compared(jobs.iter().find(|job| job.name == "ask").unwrap());
    // All of a job's lines: `JobStep::with` leaves out a `sparse-checkout` over several lines.
    let lines = jobs.iter().flat_map(|job| job.body.lines()).filter(|line| !line.trim().starts_with('#'));
    let words =
        lines.flat_map(|line| line.split(|c: char| !(c.is_ascii_alphanumeric() || "._-/".contains(c))));
    let paths = words.filter_map(|word| {
        let (before, path) = word.split_once("tools/")?;
        (before.is_empty() || before.ends_with('/')).then(|| format!("tools/{}", path.trim_end_matches('.')))
    });
    let mut missing: Vec<_> =
        paths.filter(|path| path != "tools/lib/warm-name.sh" && !compared.contains(&path.as_str())).collect();
    missing.sort();
    missing.dedup();
    missing
}

/// A small workflow made like warm.yml: `ask` compares `list` and runs `names`, a job runs `run`, another checks out
/// `sparse`. Made up here, so that no change to warm.yml can fail a case below.
fn made_up(list: &str, names: &str, run: &str, sparse: &str) -> String {
    format!(
        "jobs:
  ask:
    steps:
      - id: ask
        run: |
          name=$({names})
          for file in .github/workflows/warm.yml {list}; do
            cmp -s \"$file\" \"main-now/$file\" || build=false
          done
  build:
    needs: ask
    steps:
      # tools/lib/only-in-a-comment.sh
      - run: {run}
  publish:
    needs: [ask, build]
    steps:
      - uses: actions/checkout@v5
        with:
          sparse-checkout: {sparse}
          persist-credentials: false
      - run: tools/lib/old.sh up
"
    )
}

/// One left out brings #2245 back for that script: the runs that wait fail with its old copy, ahead of its fix.
#[test]
fn every_script_the_workflow_runs_is_compared_with_mains() {
    assert_eq!(
        not_compared(WARM),
        [""; 0],
        "add it to the list that `ask` in warm.yml compares (decision 2245)"
    );

    let (old, new, name) = ("tools/lib/old.sh", "tools/lib/new.sh", "tools/lib/warm-name.sh");
    assert_eq!(not_compared(&made_up(old, name, "cargo test", old)), [""; 0]);
    assert_eq!(not_compared(&made_up("", name, "cargo test", old)), [old], "taken out of the list");
    // Each is named until the list has it, wherever in the list it stands.
    let named = |names: &str, run: &str, sparse: &str| {
        assert_eq!(not_compared(&made_up(old, names, run, sparse)), [new], "{names}, {run}, {sparse}");
        for list in [format!("{old} {new}"), format!("{new} {old}")] {
            assert_eq!(not_compared(&made_up(&list, names, run, sparse)), [""; 0], "{list}");
        }
    };
    for run in [new, "./tools/lib/new.sh", "main-now/tools/lib/new.sh", "\"$PWD/tools/lib/new.sh\" up"] {
        named(name, run, old);
        named(name, &format!("|\n          cargo test\n          {run}"), old);
        named(run, "cargo test", old);
    }
    named(name, "cargo test", new);
    named(name, "cargo test", &format!("|\n            {old}\n            {new}"));
}
