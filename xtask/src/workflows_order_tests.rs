//! What `specs/tla/BuildTime.tla` takes as given of the workflows of a pull request (decision 2184): GitHub starts the runs
//! of two events in any order, so none ends the run of another commit, what its event said is asked for again, and
//! `older-runs.yml` alone, from `main`, ends what an older push left.

use super::jobs::{JobStep, jobs};
use super::triggers::{ends_a_run, events, problems};
use crate::scan::strip_hash_comments;
use crate::temp_folder::{TempFolder, write_program};
use crate::test_programs::program;

fn read(file: &str) -> String {
    std::fs::read_to_string(crate::own_tree::file(file)).expect(file)
}

fn workflow(file: &str) -> String {
    read(&format!(".github/workflows/{file}"))
}

/// A workflow of a pull request with this `concurrency`.
fn with(concurrency: &str) -> String {
    format!("on:\n  pull_request:\n\nconcurrency:\n{concurrency}\njobs:\n")
}

fn refused(text: &str) -> bool {
    problems(text).iter().any(|(_, said)| said.contains("one group for two of its commits"))
}

/// Word for word, the groups of build-time.yml, walk.yml, ci.yml and mac.yml until #2184.
const ONE_FOR_THE_PULL_REQUEST: [&str; 4] = [
    "  group: >-\n    build-time-${{ github.ref }}${{ github.event.label && github.event.label.name != 'build-time-signed-off' &&\n    format('-{0}', github.run_id) || '' }}\n  cancel-in-progress: true\n",
    "  group: walk-${{ github.event.pull_request.number || github.run_id }}\n  cancel-in-progress: true\n",
    "  group: ci-${{ github.ref }}\n  cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}\n",
    "  group: mac-${{ github.ref }}\n  cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}\n",
];

#[test]
fn refuses_one_group_for_two_commits_of_a_pull_request() {
    for group in ONE_FOR_THE_PULL_REQUEST {
        assert!(refused(&with(group)), "{group}");
    }
    let found = problems(&with(ONE_FOR_THE_PULL_REQUEST[2]));
    assert_eq!(found.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [4], "{found:?}");
    for other in [
        "  cancel-in-progress: true\n  group: x-${{ github.head_ref }}\n",
        "  group: x # ${{ github.event.pull_request.head.sha }}\n  cancel-in-progress: true\n",
        "  group: x-github.event.pull_request.head.sha\n  cancel-in-progress: true\n",
        // The commit it is merged into, and one that is there only for a label or only after a push.
        "  group: x-${{ github.event.pull_request.base.sha }}\n  cancel-in-progress: true\n",
        "  group: x-${{ github.event.label && github.event.pull_request.head.sha || '' }}\n  cancel-in-progress: true\n",
        "  group: x-${{ github.ref || github.event.pull_request.head.sha }}\n  cancel-in-progress: true\n",
        "  group: x-${{ github.event.after }}\n  cancel-in-progress: true\n",
        "  group: x-${{ github.event.pull_request.head.sha == 'x' }}\n  cancel-in-progress: true\n",
    ] {
        assert!(refused(&with(other)), "{other}");
    }
    let text = with(ONE_FOR_THE_PULL_REQUEST[1]);
    for (was, is) in [
        ("on:\n  pull_request:\n", "on: [push, pull_request]\n"),
        ("on:\n  pull_request:\n", "'on':\n  pull_request:\n    types: [labeled]\n"),
        ("on:\n  pull_request:\n", "on:\n  pull_request_target:\n"),
    ] {
        assert!(refused(&text.replacen(was, is, 1)), "{is}");
    }
    let job = "    concurrency:\n      group: x\n      cancel-in-progress: true\n";
    assert!(refused(&format!("on: pull_request\njobs:\n  a:\n{job}")));
    assert!(refused("on: pull_request\nconcurrency: { group: x, cancel-in-progress: true }\n"));
}

/// GitHub ends the run that waits when one more of its group comes, whatever `cancel-in-progress` says.
#[test]
fn refuses_one_group_for_two_commits_that_only_queues_their_runs() {
    for concurrency in [
        "\n  group: \"qa-${{ github.ref }}\"\n  cancel-in-progress: false\n",
        "\n  cancel-in-progress: false\n  group: qa-${{ github.ref }}\n",
        "\n  group: qa-${{ github.ref }}\n",
        "\n  group: >-\n    qa-${{\n    github.ref }}\n",
        " { group: qa, cancel-in-progress: false }\n",
        " { group: qa }\n",
        " qa-${{ github.ref }}\n",
        "\n  qa-${{ github.ref }}\n",
        // What differs is not in the group.
        "\n  group: qa\n  cancel-in-progress: ${{ github.sha == 'x' || github.sha }}\n",
    ] {
        let text = format!("on:\n  pull_request:\n\nconcurrency:{concurrency}\njobs:\n");
        assert!(refused(&text), "{text}");
    }
    let job = "on: pull_request\njobs:\n  a:\n    concurrency:\n      group: x\n    steps:\n";
    assert!(refused(job));
}

#[test]
fn passes_a_group_of_each_commit() {
    for group in [
        "  group: x-${{ github.ref }}-${{ github.event.pull_request.head.sha }}\n  cancel-in-progress: true\n",
        "  group: x-${{github.event.pull_request.head.sha || github.run_id}}\n  cancel-in-progress: true\n",
        "  group: x-${{ github.sha }}\n  cancel-in-progress: true\n",
        "  group: >-\n    x${{ github.event.pull_request &&\n    format('-{0}', github.event.pull_request.head.sha) || '' }}\n  cancel-in-progress: true\n",
        "  group: x-${{ github.event.pull_request.head.sha }}\n  cancel-in-progress: false\n",
        "  cancel-in-progress: false\n  group: x-${{ github.event.pull_request.head.sha }}\n",
        "  group: x-${{ github.event.pull_request.head.sha }}\n",
    ] {
        assert!(!refused(&with(group)), "{group}");
    }
    assert!(!refused("on: pull_request\nconcurrency: x-${{ github.sha }}\njobs:\n"));
    assert!(!refused("on: pull_request\njobs:\n"));
    let on_main = with(ONE_FOR_THE_PULL_REQUEST[2]).replacen("pull_request:", "push:", 1);
    assert!(!refused(&on_main), "{on_main}");
}

/// Every workflow of a pull request whose newer run ends the older one: by its file and its name.
fn sweeps() -> Vec<(String, String)> {
    let dir = crate::own_tree::file(".github/workflows");
    let mut found = Vec::new();
    for file in std::fs::read_dir(dir).unwrap().map(|file| file.unwrap().path()) {
        let text = strip_hash_comments(&std::fs::read_to_string(&file).unwrap());
        if events(&text).iter().any(|(_, event)| event == "pull_request") && ends_a_run(&text) {
            let name = text.lines().find_map(|line| line.strip_prefix("name: ")).expect("a name").trim();
            found.push((file.file_name().unwrap().to_string_lossy().into_owned(), name.to_owned()));
        }
    }
    found.sort();
    found
}

/// One more that ends its older runs would have none that ends an older push's.
#[test]
fn the_sweep_knows_every_workflow_whose_runs_a_push_replaces() {
    let (files, names): (Vec<_>, Vec<_>) = sweeps().into_iter().unzip();
    assert_eq!(files, ["build-time.yml", "ci.yml", "mac.yml", "walk.yml"]);
    let text = strip_hash_comments(&workflow("older-runs.yml"));
    assert!(
        text.contains(&format!("    workflows: [{}]\n    types: [requested]\n", names.join(", "))),
        "{text}"
    );
    let listed: Vec<String> = files.iter().map(|file| format!("\"{file}\"")).collect();
    let script = read("tools/factory/older_runs.py");
    assert!(script.contains(&format!("\nWORKFLOWS = ({})\n", listed.join(", "))));
}

/// It may stop any run of ours, so nothing but `main`'s script is there for it to run, and it takes a number alone.
#[test]
fn the_sweep_runs_mains_script_and_none_of_the_pull_requests_code() {
    let text = strip_hash_comments(&workflow("older-runs.yml"));
    let named: Vec<String> = events(&text).into_iter().map(|(_, event)| event).collect();
    assert_eq!(named, ["workflow_run"]);
    assert!(text.contains("\npermissions: {}\n"));
    let jobs = jobs(&text);
    let [job] = &jobs[..] else { panic!("one job: {text}") };
    let may = "    permissions:\n      contents: read\n      pull-requests: read\n      actions: write\n    steps:\n";
    let body: String =
        job.body.lines().filter(|line| !line.trim().is_empty()).map(|line| format!("{line}\n")).collect();
    assert!(body.contains(may), "{body}");
    assert!(body.contains("    if: github.event.workflow_run.event == 'pull_request'\n"), "{body}");
    let uses: Vec<&JobStep> = job.steps.iter().filter(|step| step.uses.is_some()).collect();
    assert_eq!(uses.len(), 1, "{body}");
    assert!(uses[0].uses.as_deref().unwrap().starts_with("actions/checkout@"));
    assert!(uses[0].with.contains(&("ref".to_owned(), "main".to_owned())), "{:?}", uses[0].with);
    let steps = body.split_once("    steps:\n").unwrap().1;
    let takes: Vec<&str> =
        steps.lines().filter(|line| line.contains("github.event")).map(str::trim).collect();
    assert_eq!(takes, ["RUN: ${{ github.event.workflow_run.id }}"]);
    // One goes and one waits, for each branch: a run by hand of the same branch takes no place.
    let queue = "concurrency:\n  group: >-\n    older-runs-${{ github.event.workflow_run.event }}-${{ \
                 github.event.workflow_run.head_repository.id }}-${{\n    \
                 github.event.workflow_run.head_branch }}\n  cancel-in-progress: false\n";
    assert!(text.contains(queue), "{text}");
}

/// Runs the script of the step `name` of `file`, with a `gh` that does `gh`: whether it ended well, and its outputs.
fn asks(file: &str, name: &str, gh: &str, env: &[(&str, &str)]) -> (bool, String) {
    let dir = TempFolder::new("order");
    std::fs::write(dir.join("out"), "").unwrap();
    // The fetches, whose answer nobody reads here, the merge's first parent, and what a Mac does not have.
    let git = "case $1 in fetch) ;; cat-file) echo parent base ;; *) echo base ;; esac";
    for (name, text) in [("gh", gh), ("git", git), ("timeout", "shift; exec \"$@\"")] {
        write_program(&dir.join(name), &format!("#!/bin/sh\n{text}\n"));
    }
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let ran = program("bash")
        .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", step(file, name).run.as_deref().unwrap()])
        .envs([("PATH", path.as_str()), ("GITHUB_REPOSITORY", "x/y")])
        .envs([("GITHUB_OUTPUT", dir.join("out")), ("GITHUB_ENV", dir.join("env"))])
        .env("RUNNER_TEMP", dir.join(""))
        .envs(env.iter().copied())
        .output()
        .unwrap();
    (ran.status.success(), std::fs::read_to_string(dir.join("out")).unwrap())
}

fn step(file: &str, name: &str) -> JobStep {
    let text = workflow(file);
    let line = text.split_once(&format!("- name: {name}\n")).expect(name).0.lines().count();
    jobs(&text).into_iter().flat_map(|job| job.steps).find(|step| step.line == line).expect(name)
}

/// A question without an answer ends no job, and what the event said stands: it walks no less, and signs off no more.
#[test]
fn a_run_goes_by_the_label_and_the_draft_as_they_are_now() {
    let walk = |gh: &str, draft: &str| {
        asks("walk.yml", "Whether it is a draft now", gh, &[("NUMBER", "7"), ("DRAFT", draft)])
    };
    let pull = "[ \"$2\" = repos/x/y/pulls/7 ] && echo";
    assert_eq!(walk(&format!("{pull} false"), "true"), (true, "draft=true\ndraft=false\n".to_owned()));
    assert_eq!(walk(&format!("{pull} true"), "false"), (true, "draft=false\ndraft=true\n".to_owned()));
    for draft in ["true", "false"] {
        assert_eq!(walk("exit 1", draft), (false, format!("draft={draft}\n")));
    }
    // By hand there is no pull request to ask for.
    let by_hand = [("NUMBER", ""), ("DRAFT", "")];
    let none = "Whether it is a draft now";
    assert_eq!(asks("walk.yml", none, "exit 1", &by_hand), (true, "draft=\n".to_owned()));

    // Beside the fetches of the base, which a question without an answer leaves as they are.
    let signed = |gh: &str, number: &str| {
        let event = if number.is_empty() { "push" } else { "pull_request" };
        let env = [("NUMBER", number), ("BASE", "b"), ("GITHUB_SHA", "s"), ("GITHUB_EVENT_NAME", event)];
        asks("build-time.yml", "Fetch the base, and ask whether it is signed off now", gh, &env)
    };
    let labels = "[ \"$2\" = \"repos/x/y/issues/7/labels?per_page=100\" ] && echo";
    for now in ["true", "false"] {
        assert_eq!(signed(&format!("{labels} {now}"), "7"), (true, format!("signed={now}\n")));
    }
    assert_eq!(signed("echo true; exit 1", "7"), (true, String::new()));
    assert_eq!(signed("echo true", ""), (true, String::new()));
    let builds = workflow("build-time.yml");
    let falls_back = "LABELLED: ${{ steps.now.outputs.signed || \
                      contains(github.event.pull_request.labels.*.name, 'build-time-signed-off') }}\n";
    assert!(builds.contains(falls_back));

    let text = workflow("walk.yml");
    let own = text.split_once(&format!("- name: {none}\n")).unwrap().1.split_once("run: |").unwrap().0;
    assert!(own.contains("        continue-on-error: true\n        timeout-minutes: 1\n"), "{own}");
    // The event's own copy is read there and nowhere else.
    assert_eq!(strip_hash_comments(&workflow("walk.yml")).matches("pull_request.draft").count(), 1);
}

/// Neither starts its work later: no job waits ahead of the first, and nothing is asked before the code is there.
#[test]
fn nothing_waits_ahead_of_the_first_work() {
    for (file, first) in [("walk.yml", "walk-build"), ("build-time.yml", "clean-build")] {
        let jobs = jobs(&workflow(file));
        assert_eq!(jobs[0].name, first);
        assert!(!jobs[0].body.contains("    needs:"), "{file}");
        assert!(jobs[0].steps[0].uses.as_deref().is_some_and(|uses| uses.starts_with("actions/checkout@")));
    }
}

/// The steps of walk.yml that are given the run's token. Neither runs the pull request's code.
const HAVE_THE_TOKEN: [&str; 2] = ["Whether it is a draft now", "The newest night's walk of main"];

/// Whether those steps of `text`, a walk.yml, have the token and nothing else has.
pub(super) fn only_its_two_steps_have_the_token(text: &str) -> bool {
    let steps = jobs(text).into_iter().flat_map(|job| job.steps);
    let given = steps.filter(|step| step.env.iter().any(|(_, value)| value.contains("github.token")));
    let names: Vec<&str> =
        given.map(|step| text.lines().nth(step.line - 1).unwrap_or_default().trim()).collect();
    names == HAVE_THE_TOKEN.map(|name| format!("- name: {name}")) && text.matches("github.token").count() == 2
}

/// Counted alone, two tokens are two wherever they are: also beside the pull request's own code.
#[test]
fn the_walks_token_goes_to_no_other_step() {
    let text = strip_hash_comments(&workflow("walk.yml"));
    assert!(only_its_two_steps_have_the_token(&text), "{text}");
    let token = "          GH_TOKEN: ${{ github.token }}\n";
    for of in HAVE_THE_TOKEN {
        let (above, own) = text.split_once(&format!("- name: {of}\n")).expect(of);
        let without = format!("{above}- name: {of}\n{}", own.replacen(token, "", 1));
        let walk = "      - name: The walk\n";
        let moved = without.replacen(walk, &format!("{walk}        env:\n{token}"), 1);
        assert_eq!(moved.matches("github.token").count(), 2, "{moved}");
        assert!(!only_its_two_steps_have_the_token(&moved), "{of}");
    }
}
